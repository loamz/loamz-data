# The sandbox's root filesystem: Python with Polars and PyIceberg, nothing else that the code does not need. The sandbox mounts it read-only.
FROM python:3.13-slim@sha256:168d3a5d10f2152f8e8d77b6843ac82c22a846cfefeef7afdf9aa630404e82a7
# What code in a sandbox analyses data with, and what jobs read and write tables with (Polars, PyIceberg with pyarrow); what a knowledge base
# reads PDF and Word files with (pypdf is pure Python; python-docx reads the file's XML with lxml); and what an ingest job reads a database with
# (dlt, psycopg2, SQLAlchemy). Versions are recorded in /opt/versions.txt and listed in docs/ops/sandbox-image.md.
# Every package is installed from a lock with its checksum: change the .in file, then run the command at the top of the .txt.
COPY requirements.txt feast.txt /tmp/lock/
RUN pip install --no-cache-dir --only-binary=:all: --require-hashes -r /tmp/lock/requirements.txt \
 && pip freeze > /opt/versions.txt && rm -rf /root/.cache
# The feature store's jobs run Feast (proposal 0017). Feast needs pandas below 3, and the packages above use pandas 3, so Feast has its own
# folder with its own pandas, numpy and pyarrow: a job script puts /opt/feast first on sys.path before it imports any of them, and ordinary
# code never sees them. Its pins are in /opt/feast-versions.txt.
RUN pip install --no-cache-dir --only-binary=:all: --require-hashes --target /opt/feast -r /tmp/lock/feast.txt \
 && pip freeze --path /opt/feast > /opt/feast-versions.txt && rm -rf /root/.cache /tmp/lock
