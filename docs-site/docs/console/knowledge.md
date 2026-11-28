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
- **Models:** hybrid needs an **embedding model** and graph needs a **graph model**. Both are endpoints of the AI gateway that you may use: a
  workspace admin adds them and gives you access. With none, the dialog says so.

## The page

- **Index:** the state, the numbers, the last error, **Index now** / **Re-index** (you need MODIFY), and **View run**. A run reads the sources as you, then
  the server embeds the text and reads the graph through the gateway, also as you, so the gateway's budgets and usage count against you. If the
  embedding model has changed since the index was made, the run fails and says so; **Rebuild** indexes every document again.
- **Sources:** what is indexed. Only people who may modify the knowledge base see it.
- **Strategies:** what each strategy does and which models it uses.
- **Search:** ask a question; pick a strategy or compare all of them. Searching with *hybrid* sends your question to the embedding model as you, so you
  need access to that model as well as to the knowledge base. Results show where they come from; **open file** downloads the source if you may read it.
- **Outline:** walk a document's sections.
- **Permissions:** who may read or change it.

## Good to know

- Results are filtered by what you may read **now**; a file you lose access to disappears from your answers at once.
- Indexing skips files that did not change.
- The graph asks the model once per passage, so it suits sources of up to a few thousand passages.
