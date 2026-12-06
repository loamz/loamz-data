# The sandbox image

SQL and jobs run in a gVisor sandbox with no network, from a root filesystem built once per machine:

    server/runner/rootfs/build.sh [folder]        # default ~/.cache/loamz/rootfs; LOAMZ_ROOTFS for the agent

It is `server/runner/rootfs/Dockerfile`, on Python 3.12, with these pinned (`/opt/versions.txt` in the image lists everything installed):

| package | why |
| --- | --- |
| polars 2.1.0, pyiceberg 0.12.0, pyarrow 26.0.1 | what a job reads and writes tables with: Polars the rows, PyIceberg the catalog and commits |
| pandas 3.1.1, numpy 2.5.4, matplotlib 3.11.2 | what a job analyses data with, beside Polars |
| duckdb 2.0.0 (and its httpfs, avro, iceberg extensions) | only the SQL statement worker (`run_sql.py`), until it is replaced; no job uses it |
| pypdf 7.2.0 | reads PDF files for a knowledge base (pure Python) |
| python-docx 1.2.0, lxml 6.2.0, typing_extensions 4.16.0 | reads Word (.docx) files for a knowledge base |
| dlt 1.9.0, psycopg2-binary, SQLAlchemy | reads a database for an ingest job; psycopg2 also writes the feature store's online values |
| feast 0.68.0, in `/opt/feast` | the feature store's joins and materialization (proposal 0017) |

Feast needs pandas below 3, and the image's own code uses pandas 3, so Feast is installed in a folder of its own (`/opt/feast`, with its own
pandas 2, numpy and pyarrow; `/opt/feast-versions.txt` lists them). Only the feature store's job scripts put that folder on `sys.path`; every
other job sees the packages above. It adds about 550 MB to the filesystem.

A compute machine needs the filesystem built again to run feature jobs (`server/runner/rootfs/build.sh`); with an older one a feature job fails with
`No module named 'feast'`. To try a new filesystem while others use the current one, build it beside it:
`server/runner/rootfs/build.sh ~/.cache/loamz/rootfs-features` and start that agent with `LOAMZ_ROOTFS` pointing at it.

## Reading untrusted documents

The knowledge index job (`server/server/src/compute/knowledge/index_job.py`) opens PDF and Word files that anyone with write access to a volume may
have put there. Each file is bounded: 20 MB, 500 PDF pages, 4 million characters of text, a Word package of at most 2000 parts and 100 MB unpacked, and 30
seconds (an alarm). A file over a bound, damaged, protected by a password, or with no text is **left out** and named to the person with a plain reason; it
never fails the run and its content is never put in the reason. The job has no network, 512 MB of memory and 10 minutes.

A change to this file means the root filesystem must be built again on every compute machine (`build.sh`); a machine with the old one still indexes
Markdown, HTML and text, and leaves PDF and Word files out with "could not be read (ModuleNotFoundError)".
