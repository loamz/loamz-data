# Extracts documents in the sandbox. The server embeds, reads the graph out with the gateway's models, and persists the JSONL output after this
# job succeeds (the sandbox has no network).
import base64
import hashlib
import html.parser
import io
import json
import os
import re
import signal
import sys
import traceback
import zipfile

import polars as pl

SPEC = json.loads(base64.b64decode("__SPEC__"))
MAX_FILE_BYTES = 32 * 1024 * 1024
MAX_TOTAL_BYTES = 256 * 1024 * 1024
MAX_RECORDS = 100_000
# PDF and Word files are untrusted and expensive to open: bounded in bytes, pages, text and time. A file over a bound is left out, and said so.
MAX_BINARY_BYTES = 20 * 1024 * 1024
MAX_PDF_PAGES = 500
MAX_TEXT_CHARS = 4_000_000
MAX_DOCX_UNPACKED_BYTES = 100 * 1024 * 1024
MAX_DOCX_PARTS = 2000
READ_SECONDS = 30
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


class LeftOut(Exception):
    """A file that is not indexed, with the plain reason a person is told (never a part of the file's content)."""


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
PDF_SUFFIXES = {".pdf"}
WORD_SUFFIXES = {".docx"}


class _TooSlow(Exception):
    pass


def _alarm(_signal, _frame):
    raise _TooSlow()


def read_document(data, filename):
    """Sections of a document, by its headings: Markdown, HTML and Word have headings, a PDF has pages, other text is one section titled by its
    file name. A file that is not read raises LeftOut with the reason, so it is named to the person and the rest are still indexed."""
    suffix = os.path.splitext(filename)[1].lower()
    binary = suffix in PDF_SUFFIXES | WORD_SUFFIXES
    if suffix not in TEXT_SUFFIXES | MARKDOWN_SUFFIXES | HTML_SUFFIXES | PDF_SUFFIXES | WORD_SUFFIXES:
        raise LeftOut("not a kind of file that is read")
    if binary and len(data) > MAX_BINARY_BYTES:
        raise LeftOut("larger than %d MB" % (MAX_BINARY_BYTES // (1024 * 1024)))
    if not binary and b"\0" in data[:4096]:
        raise LeftOut("not text")
    signal.signal(signal.SIGALRM, _alarm)
    signal.alarm(READ_SECONDS)
    try:
        if suffix in PDF_SUFFIXES:
            return read_pdf(data, filename)
        if suffix in WORD_SUFFIXES:
            return read_word(data, filename)
        return read_text(data, filename, suffix)
    except LeftOut:
        raise
    except MemoryError:
        raise LeftOut("needs more memory than an index job has")
    except _TooSlow:
        raise LeftOut("took more than %d seconds to read" % READ_SECONDS)
    except Exception as error:  # a damaged file: the kind of error is said, the content never
        raise LeftOut("could not be read (%s)" % type(error).__name__)
    finally:
        signal.alarm(0)


def read_pdf(data, filename):
    """One section per page that has text, under the file's name. A PDF with a password or with no text (a scan) is left out."""
    from pypdf import PdfReader

    reader = PdfReader(io.BytesIO(data), strict=False)
    if reader.is_encrypted:
        raise LeftOut("protected by a password")
    if len(reader.pages) > MAX_PDF_PAGES:
        raise LeftOut("more than %d pages" % MAX_PDF_PAGES)
    sections, characters = [], 0
    for number, page in enumerate(reader.pages, 1):
        text = (page.extract_text() or "").strip()
        characters += len(text)
        if characters > MAX_TEXT_CHARS:
            raise LeftOut("more than %d million characters of text" % (MAX_TEXT_CHARS // 1_000_000))
        if text:
            sections.append(Section([filename, "Page %d" % number], text))
    if not sections:
        raise LeftOut("has no text to read (a scan?)")
    return Document(sections)


def read_word(data, filename):
    """Sections by the document's headings (Title and Heading 1 to 9 styles); a table is read row by row, cells joined with ` | `."""
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        parts = package.infolist()
        if len(parts) > MAX_DOCX_PARTS or sum(part.file_size for part in parts) > MAX_DOCX_UNPACKED_BYTES:
            raise LeftOut("larger than it looks when unpacked")
    from docx import Document as WordDocument
    from docx.table import Table
    from docx.text.paragraph import Paragraph

    document = WordDocument(io.BytesIO(data))
    lines, characters = [], 0

    def add(line):
        nonlocal characters
        characters += len(line)
        if characters > MAX_TEXT_CHARS:
            raise LeftOut("more than %d million characters of text" % (MAX_TEXT_CHARS // 1_000_000))
        lines.append(line)

    for child in document.element.body.iterchildren():
        if child.tag.endswith("}p"):
            paragraph = Paragraph(child, document)
            style = (paragraph.style.name if paragraph.style is not None else "") or ""
            text = paragraph.text.strip()
            heading = re.fullmatch(r"Heading ([1-9])", style)
            if text and (heading or style == "Title"):
                add("#" * (int(heading.group(1)) if heading else 1) + " " + text)
            elif text:
                add(text)
        elif child.tag.endswith("}tbl"):
            for row in Table(child, document).rows:
                cells = []
                for cell in row.cells:
                    if cell.text.strip() and (not cells or cell.text.strip() != cells[-1]):
                        cells.append(cell.text.strip())
                if cells:
                    add(" | ".join(cells))
    document = read_text("\n".join(lines).encode("utf-8"), filename, ".md")
    if not document.sections:
        raise LeftOut("has no text to read")
    return document


def read_text(data, filename, suffix):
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
    """`data` is the file's bytes, or its size (an int) when it is too large to be read at all: then it is left out, with a stand-in for its hash
    that the server computes the same way when it checks whether the file changed (knowledge/service.rs `volume_files`)."""
    global total_bytes
    filename = os.path.basename(path) or "document.txt"
    if isinstance(data, int):
        content_hash = digest("size:%d" % data)
    else:
        total_bytes += len(data)
        if total_bytes > MAX_TOTAL_BYTES:
            raise ValueError("the sources exceed the indexing limit")
        content_hash = hashlib.sha256(data).hexdigest()
    try:
        if isinstance(data, int):
            raise LeftOut("larger than %d MB" % (MAX_FILE_BYTES // (1024 * 1024)))
        document = read_document(data, filename)
    except LeftOut as why:
        # Said to the server, which tells the person who asked (`last_run.left_out`); the rest of the files are still indexed.
        write(outputs["chunks"], {
            "type": "skipped", "source_id": source["id"], "source_kind": source["kind"],
            "path": path, "content_hash": content_hash, "reason": str(why)
        })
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
    """The files the server chose for this source (it listed the folder and matched the patterns: the sandbox may read files but not list them),
    each with its size. A file that is gone by now is not an error: the next index sees what changed."""
    import loamz

    fs = loamz.fs()
    address = loamz.path(source["mount"], source["folder"])[len("s3://"):]
    root = address.rstrip("/")
    if not root:
        raise ValueError("the source volume path is not available")
    for relative, size in source["files"]:
        path = "/".join(part for part in (source["folder"], relative) if part)
        if size > MAX_FILE_BYTES:
            yield path, size
            continue
        try:
            with fs.open_input_file(root + "/" + relative) as file:
                data = file.read(MAX_FILE_BYTES + 1)
        except FileNotFoundError:
            continue
        yield path, data


def table_copy(folder):
    """The table the runner copied into `folder` (its whole folder: metadata and data) as a PyIceberg table read from that copy. Its
    metadata names files by their address in the bucket; a link makes each address a path here. (loamz_doors.table_copy, which a
    job without doors is not given.)"""
    import tempfile

    import pyarrow.fs as pafs
    from pyiceberg.table import StaticTable

    with open(os.path.join(folder, "loamz-table.json"), encoding="utf-8") as file:
        table = StaticTable.from_metadata(os.path.join(folder, json.load(file)["metadata"]))
    root = tempfile.mkdtemp(prefix="loamz-table-")
    link = os.path.join(root, table.metadata.location.split("://", 1)[1].strip("/"))
    os.makedirs(os.path.dirname(link), exist_ok=True)
    os.symlink(os.path.abspath(folder), link)
    local = pafs.SubTreeFileSystem(root, pafs.LocalFileSystem())
    table.io.fs_by_scheme = lambda scheme, netloc: local
    return table


def table_documents(source):
    # The runner copies a table input to /inputs/<mount>, the name the server gave it.
    table = table_copy("/inputs/" + source["mount"])
    rows = pl.from_arrow(table.scan(selected_fields=tuple({source["id_column"], source["text_column"]})).to_arrow())
    for row_id, text in zip(rows[source["id_column"]], rows[source["text_column"]]):
        path = "rows/" + digest(str(row_id)) + ".txt"
        yield path, str(text).encode("utf-8")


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
    # The run's own log, which only the person who asked can read (as they may read the sources): the traceback is how a failure is found.
    traceback.print_exc()
    sys.exit("knowledge extraction failed")
