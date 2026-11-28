# Extracts documents in the sandbox. The server embeds, reads the graph out with the gateway's models, and persists the JSONL output after this
# job succeeds (the sandbox has no network).
import fnmatch
import hashlib
import html.parser
import json
import os
import re
import sys

import duckdb
import loamz
from pyarrow.fs import FileSelector, FileType

SPEC = json.loads(bytes.fromhex("__SPEC__").decode())
MAX_FILE_BYTES = 32 * 1024 * 1024
MAX_TOTAL_BYTES = 256 * 1024 * 1024
MAX_RECORDS = 100_000
records = 0
total_bytes = 0


class Section:
    """A run of text under a path of headings (`heading_path`, outermost first); `title` is the innermost."""

    def __init__(self, heading_path, text):
        self.heading_path = heading_path
        self.title = heading_path[-1] if heading_path else ""
        self.text = text


class Document:
    def __init__(self, sections):
        self.sections = sections


class _Html(html.parser.HTMLParser):
    """Text of a page as Markdown-like lines: headings become `#` lines, scripts and styles are dropped."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.lines, self.skip = [], 0

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style"):
            self.skip += 1
        elif re.fullmatch(r"h[1-6]", tag):
            self.lines.append("\n" + "#" * int(tag[1]) + " ")
        elif tag in ("p", "div", "li", "br", "tr", "section"):
            self.lines.append("\n")

    def handle_endtag(self, tag):
        if tag in ("script", "style") and self.skip:
            self.skip -= 1
        elif re.fullmatch(r"h[1-6]", tag):
            self.lines.append("\n")

    def handle_data(self, data):
        if not self.skip:
            self.lines.append(data)


TEXT_SUFFIXES = {".txt", ".text", ".log", ".csv", ".tsv", ".json", ".jsonl", ".yaml", ".yml", ".rst", ".sql", ".py"}
MARKDOWN_SUFFIXES = {".md", ".markdown"}
HTML_SUFFIXES = {".html", ".htm"}


def read_document(data, filename):
    """Sections of a document, by its headings. Markdown and HTML have headings; other text is one section titled by its file name.
    Anything else (a PDF, an office file, an image) is not read here: say so by returning None, so the file is left out and named."""
    suffix = os.path.splitext(filename)[1].lower()
    if suffix not in TEXT_SUFFIXES | MARKDOWN_SUFFIXES | HTML_SUFFIXES or b"\0" in data[:4096]:
        return None
    text = data.decode("utf-8", errors="replace")
    if suffix in HTML_SUFFIXES:
        parser = _Html()
        parser.feed(text)
        text = "".join(parser.lines)
        suffix = ".md"
    if suffix not in MARKDOWN_SUFFIXES:
        return Document([Section([filename], text.strip())] if text.strip() else [])
    sections, stack, body, fenced = [], [], [], False

    def close():
        value = "\n".join(body).strip()
        if value:
            sections.append(Section([title for _, title in stack] or [filename], value))
        body.clear()

    for line in text.splitlines():
        if line.lstrip().startswith(("```", "~~~")):
            fenced = not fenced
        heading = None if fenced else re.fullmatch(r"\s{0,3}(#{1,6})\s+(.*?)\s*#*\s*", line)
        if heading:
            close()
            level = len(heading.group(1))
            while stack and stack[-1][0] >= level:
                stack.pop()
            stack.append((level, heading.group(2) or "(untitled)"))
        else:
            body.append(line)
    close()
    return Document(sections)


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


def add_document(source, path, data, chunk_size, chunk_overlap, outputs):
    global total_bytes
    if len(data) > MAX_FILE_BYTES:
        raise ValueError("a source file exceeds the indexing limit")
    total_bytes += len(data)
    if total_bytes > MAX_TOTAL_BYTES:
        raise ValueError("the sources exceed the indexing limit")
    content_hash = hashlib.sha256(data).hexdigest()
    filename = os.path.basename(path) or "document.txt"
    document = read_document(data, filename)
    if document is None:
        # Said in the run's own output, which the person who asked can read; the rest of the files are still indexed.
        print("left out (not a kind of file that is read): " + path, file=sys.stderr)
        return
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
    os.makedirs("/workspace", exist_ok=True)
    with open("/workspace/chunks.jsonl", "w", encoding="utf-8") as chunks_file, \
         open("/workspace/outline.jsonl", "w", encoding="utf-8") as outline_file:
        outputs = {"chunks": chunks_file, "outline": outline_file}
        for source in SPEC["sources"]:
            documents = volume_documents(source) if source["kind"] == "volume" else table_documents(source)
            for path, data in documents:
                add_document(
                    source, path, data, chunking["size"], chunking["overlap"], outputs
                )


try:
    main()
except Exception:
    sys.exit("knowledge extraction failed")
