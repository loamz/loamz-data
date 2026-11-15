# Extracts documents in the sandbox. The server embeds and persists the JSONL output after this job succeeds.
import fnmatch
import hashlib
import json
import os
import re
import sys

import duckdb
import loamz
from pyarrow.fs import FileSelector, FileType
from loamz.server.agents.features.knowledge.documents.reader import read_document

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
MAX_FILE_BYTES = 32 * 1024 * 1024
MAX_TOTAL_BYTES = 256 * 1024 * 1024
MAX_RECORDS = 100_000
records = 0
total_bytes = 0


def write(handle, record):
    global records
    records += 1
    if records > MAX_RECORDS:
        raise ValueError("the knowledge base has too many index records")
    handle.write(json.dumps(record, separators=(",", ":"), ensure_ascii=True) + "\n")


def digest(value):
    return hashlib.sha256(value.encode("utf-8")).hexdigest()


def quote(identifier):
    return '"' + identifier.replace('"', '""') + '"'


def chunks(text, size, overlap):
    step = size - overlap
    start = 0
    while start < len(text):
        end = min(start + size, len(text))
        value = text[start:end]
        if value.strip():
            yield start, value
        if end == len(text):
            break
        start += step


def add_document(source, path, data, chunk_size, chunk_overlap, outputs, graph_enabled):
    global total_bytes
    if len(data) > MAX_FILE_BYTES:
        raise ValueError("a source file exceeds the indexing limit")
    total_bytes += len(data)
    if total_bytes > MAX_TOTAL_BYTES:
        raise ValueError("the sources exceed the indexing limit")
    content_hash = hashlib.sha256(data).hexdigest()
    filename = os.path.basename(path) or "document.txt"
    document = read_document(data, filename)
    write(outputs["chunks"], {
        "type": "document", "source_id": source["id"], "source_kind": source["kind"],
        "path": path, "content_hash": content_hash
    })

    outline = {}
    for section in document.sections:
        parent = ""
        key_parts = []
        for level, title in enumerate(section.heading_path, 1):
            key_parts.append(title)
            node_id = digest(source["id"] + "\0" + path + "\0" + "\0".join(key_parts))
            node = outline.setdefault(node_id, {
                "source_id": source["id"], "path": path, "node_id": node_id,
                "parent_id": parent, "title": title, "level": level,
                "text": "", "content_hash": content_hash
            })
            if level == len(section.heading_path):
                node["text"] = (node["text"] + "\n\n" + section.text).strip()
            parent = node_id
        section_id = parent
        for start, text in chunks(section.text, chunk_size, chunk_overlap):
            chunk_id = digest(source["id"] + "\0" + path + "\0" + section_id + "\0" + str(start) + "\0" + text)
            terms = re.findall(r"\w+", text.lower())
            write(outputs["chunks"], {
                "type": "chunk", "source_id": source["id"], "source_kind": source["kind"],
                "path": path, "chunk_id": chunk_id, "section": section_id,
                "title": section.title, "text": text, "tokens": terms,
                "content_hash": content_hash
            })
            if graph_enabled:
                entities = sorted(set(re.findall(r"\b[A-Z][A-Za-z0-9_-]{2,}\b", text)))[:8]
                node_ids = []
                for name in entities:
                    node_id = digest(name.lower())
                    node_ids.append(node_id)
                    write(outputs["graph"], {
                        "type": "node",
                        "source_id": source["id"], "path": path, "chunk_id": chunk_id,
                        "node_id": node_id, "kind": "entity", "name": name
                    })
                for left, right in zip(node_ids, node_ids[1:]):
                    write(outputs["graph"], {
                        "type": "edge",
                        "source_id": source["id"], "path": path, "chunk_id": chunk_id,
                        "src": left, "rel": "co-occurs", "dst": right
                    })
    for node in outline.values():
        write(outputs["outline"], node)


def volume_documents(source):
    fs = loamz.fs()
    address = loamz.path(source["mount"], source["folder"])[len("s3://"):]
    root = address.rstrip("/")
    if not root:
        raise ValueError("the source volume path is not available")
    for info in sorted(fs.get_file_info(FileSelector(root, recursive=True)), key=lambda entry: entry.path):
        if info.type != FileType.File or not info.path.startswith(root + "/"):
            continue
        relative = info.path[len(root) + 1:]
        if not any(fnmatch.fnmatchcase(relative, glob) for glob in source["globs"]):
            continue
        if info.size > MAX_FILE_BYTES:
            raise ValueError("a source file exceeds the indexing limit")
        with fs.open_input_file(info.path) as file:
            data = file.read(MAX_FILE_BYTES + 1)
        path = "/".join(part for part in (source["folder"], relative) if part)
        yield path, data


def table_documents(source):
    folder = "/inputs/tables/" + source["id"]
    with open(folder + "/loamz-table.json", encoding="utf-8") as file:
        metadata = json.load(file)["metadata"]
    version = os.path.basename(metadata).removesuffix(".metadata.json")
    con = duckdb.connect(
        ":memory:",
        config={
            "extension_directory": os.environ.get("DUCKDB_EXTENSIONS", "/opt/duckdb-extensions"),
            "autoinstall_known_extensions": "false",
            "autoload_known_extensions": "false",
        },
    )
    con.execute("LOAD iceberg")
    con.execute(
        "CREATE VIEW source_table AS SELECT * FROM iceberg_scan(?, version = ?, allow_moved_paths = true)",
        [folder, version],
    )
    text_column = quote(source["text_column"])
    id_column = quote(source["id_column"])
    for row_id, text in con.execute(
        f"SELECT {id_column}, {text_column} FROM source_table"
    ).fetchall():
        path = "rows/" + digest(str(row_id)) + ".txt"
        yield path, str(text).encode("utf-8")
    con.close()


def main():
    chunking = next(
        (strategy.get("chunk", {}) for strategy in SPEC["strategies"] if strategy["kind"] == "hybrid"),
        {"size": 800, "overlap": 100},
    )
    graph_enabled = any(strategy["kind"] == "graph" for strategy in SPEC["strategies"])
    os.makedirs("/workspace", exist_ok=True)
    with open("/workspace/chunks.jsonl", "w", encoding="utf-8") as chunks_file, \
         open("/workspace/outline.jsonl", "w", encoding="utf-8") as outline_file, \
         open("/workspace/graph.jsonl", "w", encoding="utf-8") as graph_file:
        outputs = {
            "chunks": chunks_file, "outline": outline_file,
            "graph": graph_file
        }
        for source in SPEC["sources"]:
            documents = volume_documents(source) if source["kind"] == "volume" else table_documents(source)
            for path, data in documents:
                add_document(
                    source, path, data, chunking["size"], chunking["overlap"],
                    outputs, graph_enabled
                )


try:
    main()
except Exception:
    sys.exit("knowledge extraction failed")
