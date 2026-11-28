# Knowledge

A knowledge base lets people and agents ask questions of your files and tables. It lives in a schema like a table, is granted like one, and
answers only with what the person asking may read.

Knowledge is in the sidebar under AI.

## The list

One row per knowledge base you may see: its state, strategies, documents, chunks and when it was last indexed. A row that is indexing refreshes
by itself every few seconds.

| State | Meaning |
|---|---|
| Not indexed | Nothing has been indexed yet. |
| Indexing | A run is extracting or embedding. |
| Ready | The index answers searches. |
| Failed | The last run failed and nothing is indexed; the reason is on the Index tab. |

## Create

**Create** asks for a schema, a name and:

- **Sources:** a folder of a volume (with the file patterns to take, such as `**/*.md`) or a table (the column with the text and the column that names each row).
- **Strategies:** *hybrid* (keyword and meaning together), *tree* (a document's headings and sections) and *graph* (entities and how they relate).
- **Refresh:** *When you ask* (the default) or *When its files change*. With the second the server looks at the sources every 15 minutes, as the
  knowledge base's owner, and indexes again when a volume's files changed or a table has a new version. It never does that more than twice an hour,
  and not while an index is running.
- **Models:** hybrid needs an **embedding model** and graph needs a **graph model**. Both are endpoints of the AI gateway that you may use: a
  workspace admin adds them and gives you access. With none, the dialog says so.

## The page

- **Index:** the state, the numbers, the last error, the files that were **left out** (each with the reason), when it was last checked for changes (for those who may change it), **Index now** / **Re-index** (you need MODIFY), and **View run**. A run reads the sources as you, then
  the server embeds the text and reads the graph through the gateway, also as you, so the gateway's budgets and usage count against you. If the
  embedding model has changed since the index was made, the run fails and says so; **Rebuild** indexes every document again.
- **Sources:** what is indexed. Only people who may modify the knowledge base see it.
- **Strategies:** what each strategy does and which models it uses.
- **Search:** ask a question; pick a strategy or compare all of them. Searching with *hybrid* sends your question to the embedding model as you, so you
  need access to that model as well as to the knowledge base. Results show where they come from; **open file** downloads the source if you may read it.
- **Outline:** walk a document's sections.
- **Permissions:** who may read or change it.

## What is read

Markdown, HTML, plain text (and CSV, JSON, YAML and similar), **PDF** and **Word (.docx)** files. A PDF is read page by page, a Word file by its headings
and tables. Other files, a PDF with a password or with no text (a scan), and files over their limits (20 MB for PDF and Word, 500 pages, 30 seconds to
read) are **left out**, and the Index tab says which and why, so a knowledge base is never shown as complete while part of a folder is missing.

## Good to know

- Results are filtered by what you may read **now**; a file you lose access to disappears from your answers at once.
- Indexing skips files that did not change (it compares their content, not their dates).
- The graph asks the model once per passage, so it suits sources of up to a few thousand passages.
