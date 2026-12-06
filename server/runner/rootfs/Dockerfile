# The sandbox's root filesystem: Python with Polars and PyIceberg, nothing else that the code does not need. The sandbox mounts it read-only.
FROM python:3.12-slim
ARG DUCKDB_VERSION=2.0.0
ARG FEAST_VERSION=0.68.0
# DuckDB stays only for the SQL statement worker (run_sql.py) until it is replaced. Its Iceberg and S3 extensions are installed now, signed,
# into a fixed folder: a running sandbox has no network and cannot install any.
ENV DUCKDB_EXTENSIONS=/opt/duckdb-extensions
# What code in a sandbox analyses data with, and what jobs read and write tables with (Polars, PyIceberg with pyarrow); what a knowledge base
# reads PDF and Word files with (pypdf is pure Python; python-docx reads the file's XML with lxml); and what an ingest job reads a database with
# (dlt, psycopg2, SQLAlchemy). Versions are recorded in /opt/versions.txt and listed in docs/ops/sandbox-image.md.
RUN pip install --no-cache-dir "duckdb==${DUCKDB_VERSION}" "pyiceberg[pyarrow]==0.12.0" polars==2.1.0 pyarrow==26.0.1 pandas==3.1.1 numpy==2.5.4 matplotlib==3.11.2 \
    pypdf==7.2.0 python-docx==1.2.0 lxml==6.2.0 typing_extensions==4.16.0 \
    "setuptools<81" dlt==1.9.0 psycopg2-binary sqlalchemy \
 && pip freeze > /opt/versions.txt && rm -rf /root/.cache \
 && python -c "import duckdb,os; c=duckdb.connect(config={'extension_directory': os.environ['DUCKDB_EXTENSIONS']}); [c.execute(f'INSTALL {e}') for e in ('httpfs','avro','iceberg')]"
# The feature store's jobs run Feast (proposal 0017). Feast needs pandas below 3, and the packages above use pandas 3, so Feast has its own
# folder with its own pandas, numpy and pyarrow: a job script puts /opt/feast first on sys.path before it imports any of them, and ordinary
# code never sees them. Its pins are in /opt/feast-versions.txt.
RUN pip install --no-cache-dir --target /opt/feast "feast==${FEAST_VERSION}" \
 && pip freeze --path /opt/feast > /opt/feast-versions.txt && rm -rf /root/.cache
