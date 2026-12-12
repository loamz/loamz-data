"""The two doors of a write lease, as local addresses a program inside the sandbox can use, and the tables behind them.

The sandbox has no network. A run that writes tables is given two Unix sockets in /inputs/doors instead: one that reaches the table
catalog, one that reaches storage. Clients speak TCP, so each socket is put behind a port on 127.0.0.1 here. Nothing else leaves the
sandbox, and the doors themselves decide what is allowed (see server/runner/src/door.rs).

    import loamz_doors, polars as pl
    lake = loamz_doors.Lake(workspace, "shop")                  # the catalog `shop`, through the doors
    orders = lake.catalog.load_table("main.orders")             # PyIceberg loads and commits
    lake.scan(orders).filter(pl.col("amount") > 100)             # Polars reads
    frame.sink_iceberg(orders, mode="append", storage_options=lake.storage)
    lake.create("main.summary", frame)                           # a new table and its rows, in one commit
"""
import http.client
import io
import os
import re
import socket
import tempfile
import threading
import urllib.parse
import uuid

DOORS = "/inputs/doors"
_endpoints = {}


def _pump(source, target):
    try:
        while True:
            data = source.recv(65536)
            if not data:
                break
            target.sendall(data)
    except OSError:
        pass
    finally:
        try:
            target.shutdown(socket.SHUT_WR)
        except OSError:
            pass


def _bridge(path):
    """Listens on a free local port and passes each connection to the Unix socket at `path`. Returns the port."""
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", 0))
    server.listen(64)

    def serve():
        while True:
            client, _ = server.accept()
            door = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            try:
                door.connect(path)
            except OSError:
                client.close()
                continue
            threading.Thread(target=_pump, args=(client, door), daemon=True).start()
            threading.Thread(target=_pump, args=(door, client), daemon=True).start()

    threading.Thread(target=serve, daemon=True).start()
    return server.getsockname()[1]


def start(workspace):
    """Returns (catalog endpoint, storage endpoint): the address of the workspace's Iceberg REST catalog, and the `host:port` of an S3
    endpoint (path style, plain http) for the leased folders. Started once per program."""
    if workspace not in _endpoints:
        catalog = _bridge(f"{DOORS}/catalog.sock")
        storage = _bridge(f"{DOORS}/storage.sock")
        _endpoints[workspace] = (f"http://127.0.0.1:{catalog}/api/v1/workspaces/{workspace}/iceberg", f"127.0.0.1:{storage}")
    return _endpoints[workspace]


def egress(name):
    """Returns (host, port) on 127.0.0.1 bridged to the declared egress socket `/inputs/egress/<name>.sock`."""
    port = _bridge(f"/inputs/egress/{name}.sock")
    return "127.0.0.1", port


def _storage_options(door):
    # The door signs every request with the lease's own credentials, so what is given here is only a placeholder.
    return {
        "s3.endpoint": f"http://{door}",
        "s3.access-key-id": "door",
        "s3.secret-access-key": "door",
        "s3.region": "auto",
        "s3.force-virtual-addressing": "false",
        "aws_allow_http": "true",
    }


class Lake:
    """One catalog of the workspace, through the doors. `catalog` is a PyIceberg catalog (load, create, commit); `storage` the options
    Polars reads and writes tables with (`pl.scan_iceberg`, `sink_iceberg`), and `files` the options for one Parquet file of a table
    (`pl.read_parquet`, `sink_parquet`)."""

    def __init__(self, workspace, catalog):
        from pyiceberg.catalog.rest import RestCatalog

        catalog_endpoint, door = start(workspace)
        self._door = door
        self.storage = _storage_options(door)
        self.files = {
            "aws_endpoint_url": f"http://{door}",
            "aws_access_key_id": "door",
            "aws_secret_access_key": "door",
            "aws_region": "auto",
            "aws_allow_http": "true",
        }
        self.catalog = RestCatalog(
            catalog,
            uri=catalog_endpoint,
            warehouse=catalog,
            **{"py-io-impl": "loamz_doors.DoorFileIO", "loamz.storage-door": door},
        )

    def scan(self, table):
        """The table's current rows, as a Polars LazyFrame."""
        import polars as pl

        return pl.scan_iceberg(table, storage_options=self.storage)

    def write(self, metadata, frame):
        """Writes `frame` as one Parquet file in the data folder of the table `metadata` describes (unpartitioned), with the table's
        field ids, and returns it as an Iceberg data file for a commit. Nothing points at the file until that commit."""
        import pyarrow.parquet as pq
        from pyiceberg.io.pyarrow import (
            compute_statistics_plan,
            data_file_statistics_from_parquet_metadata,
            parquet_path_to_id_mapping,
            schema_to_pyarrow,
        )
        from pyiceberg.manifest import DataFile, DataFileContent, FileFormat
        from pyiceberg.typedef import Record

        schema = metadata.schema()
        path = f"{metadata.location.rstrip('/')}/data/{uuid.uuid4()}.parquet"
        frame.lazy().sink_parquet(path, arrow_schema=schema_to_pyarrow(schema), storage_options=self.files)
        file = _door_file_io()({"loamz.storage-door": self._door}).new_input(path)
        with file.open() as stream:
            footer = pq.read_metadata(stream)
        statistics = data_file_statistics_from_parquet_metadata(
            parquet_metadata=footer,
            stats_columns=compute_statistics_plan(schema, metadata.properties),
            parquet_column_mapping=parquet_path_to_id_mapping(schema),
        )
        return DataFile.from_args(
            _table_format_version=metadata.format_version,
            content=DataFileContent.DATA,
            file_path=path,
            file_format=FileFormat.PARQUET,
            partition=Record(),
            file_size_in_bytes=len(file),
            sort_order_id=None,
            spec_id=metadata.default_spec_id,
            equality_ids=None,
            key_metadata=None,
            **statistics.to_serialized_dict(),
        )

    def create(self, name, frame):
        """Makes the table `schema.table` with the columns of `frame` (a DataFrame or LazyFrame), and its rows, in one commit: if anything
        fails, there is no table. Columns are widened to a type Iceberg has (small and unsigned integers, categories, nanoseconds). Returns
        the rows."""
        import polars as pl

        frame = storable(frame.lazy()).collect()
        with self.catalog.create_table_transaction(
            name, schema=frame.schema.to_arrow(compat_level=pl.CompatLevel.oldest())
        ) as transaction:
            if frame.height:
                data_file = self.write(transaction.table_metadata, frame)
                with transaction.update_snapshot().fast_append() as append:
                    append.append_data_file(data_file)
        return frame.height


def storable(frame):
    """The frame with each column Iceberg has no type for cast to the nearest that keeps every value."""
    import polars as pl

    wider = {
        pl.Int8: pl.Int32, pl.Int16: pl.Int32, pl.UInt8: pl.Int32, pl.UInt16: pl.Int32, pl.UInt32: pl.Int64,
        pl.Float16: pl.Float32, pl.Categorical: pl.String, pl.Enum: pl.String, pl.Null: pl.String,
    }
    casts = {}
    for column, dtype in frame.collect_schema().items():
        if dtype.base_type() in wider:
            casts[column] = wider[dtype.base_type()]
        elif isinstance(dtype, pl.Datetime) and dtype.time_unit == "ns":
            casts[column] = pl.Datetime("us", dtype.time_zone)
    return frame.cast(casts) if casts else frame


def fit(frame, table):
    """The rows in the table's columns, by position (as an insert of every column would), each cast to the column's type: a value that
    does not fit fails the run before anything is committed."""
    import polars as pl
    from pyiceberg.io.pyarrow import schema_to_pyarrow

    target = pl.from_arrow(schema_to_pyarrow(table.schema(), include_field_ids=False).empty_table()).schema
    have = frame.collect_schema().names()
    if len(have) != len(target):
        raise ValueError(f"the data has {len(have)} columns and {table.name()[-1]} has {len(target)}")
    return frame.select(pl.col(old).cast(dtype).alias(new) for old, (new, dtype) in zip(have, target.items()))


def table_copy(folder):
    """A table the runner copied into `folder` (its whole folder: metadata and data) as a PyIceberg table read from that copy:
    `table.scan(selected_fields=...).to_arrow()`. Its metadata names its files by their address in the bucket; a link makes each
    address a path here."""
    import json

    import pyarrow.fs as pafs
    from pyiceberg.table import StaticTable

    with open(os.path.join(folder, "loamz-table.json"), encoding="utf-8") as f:
        table = StaticTable.from_metadata(os.path.join(folder, json.load(f)["metadata"]))
    root = tempfile.mkdtemp(prefix="loamz-table-")
    link = os.path.join(root, table.metadata.location.split("://", 1)[1].strip("/"))
    os.makedirs(os.path.dirname(link), exist_ok=True)
    os.symlink(os.path.abspath(folder), link)
    local = pafs.SubTreeFileSystem(root, pafs.LocalFileSystem())
    table.io.fs_by_scheme = lambda scheme, netloc: local
    return table


def _request(door, method, location, query="", body=b"", ok=(200, 204)):
    """One plain request to the storage door, with a length: it takes no chunked body, and signs the request itself."""
    parsed = urllib.parse.urlsplit(location)
    path = "/" + urllib.parse.quote(f"{parsed.netloc}/{parsed.path.lstrip('/')}", safe="/~")
    host, port = door.rsplit(":", 1)
    connection = http.client.HTTPConnection(host, int(port), timeout=600)
    try:
        connection.request(method, path + (f"?{query}" if query else ""), body=body, headers={"Content-Length": str(len(body))})
        response = connection.getresponse()
        data = response.read()
    finally:
        connection.close()
    if response.status not in ok:
        raise OSError(f"the storage door answered {response.status} to {method} {location}")
    return response.headers, data


class _Upload(io.RawIOBase):
    """A file written through the storage door: one PUT, or a multipart upload once it is larger than a part (the door takes at most
    128 MB in one request). Only a stream closed without an error is kept."""

    PART = 32 << 20

    def __init__(self, door, location, done):
        super().__init__()
        self._door, self._location, self._done = door, location, done
        self._buffer, self._etags, self._upload, self._size = bytearray(), [], None, 0

    def writable(self):
        return True

    def tell(self):
        return self._size

    def write(self, data):
        data = bytes(data)
        self._buffer += data
        self._size += len(data)
        while len(self._buffer) >= self.PART:
            self._part(bytes(self._buffer[: self.PART]))
            del self._buffer[: self.PART]
        return len(data)

    def _part(self, data):
        if self._upload is None:
            _, reply = _request(self._door, "POST", self._location, "uploads", ok=(200,))
            self._upload = re.search(rb"<UploadId>([^<]+)</UploadId>", reply).group(1).decode()
        query = urllib.parse.urlencode({"partNumber": len(self._etags) + 1, "uploadId": self._upload})
        headers, _ = _request(self._door, "PUT", self._location, query, data, ok=(200,))
        self._etags.append(headers["etag"])

    def close(self):
        if self.closed:
            return
        try:
            if self._upload is None:
                _request(self._door, "PUT", self._location, body=bytes(self._buffer), ok=(200,))
            else:
                if self._buffer:
                    self._part(bytes(self._buffer))
                parts = "".join(f"<Part><PartNumber>{n}</PartNumber><ETag>{e}</ETag></Part>" for n, e in enumerate(self._etags, 1))
                body = f"<CompleteMultipartUpload>{parts}</CompleteMultipartUpload>".encode()
                _request(self._door, "POST", self._location, urllib.parse.urlencode({"uploadId": self._upload}), body, ok=(200,))
            self._done(self._size)
        except BaseException:
            self._abort()
            raise
        finally:
            self._buffer = bytearray()
            super().close()

    def _abort(self):
        if self._upload is not None:
            try:
                _request(self._door, "DELETE", self._location, urllib.parse.urlencode({"uploadId": self._upload}), ok=(200, 204, 404))
            except OSError:
                pass
        self._upload = None

    def __exit__(self, kind, error, trace):
        if kind is None:
            self.close()
        else:
            self._abort()
            self._buffer = bytearray()
            super().close()


def _door_file_io():
    """The class `DoorFileIO`, made once."""
    if "DoorFileIO" in globals():
        return globals()["DoorFileIO"]
    from pyiceberg.io import OutputFile
    from pyiceberg.io.pyarrow import PyArrowFileIO

    class _Output(OutputFile):
        def __init__(self, file_io, location):
            super().__init__(location)
            self._io, self._size = file_io, None

        def __len__(self):
            return self._size if self._size is not None else len(self.to_input_file())

        def exists(self):
            return self.to_input_file().exists()

        def to_input_file(self):
            return self._io.new_input(self.location)

        def create(self, overwrite=False):
            if not overwrite and self.exists():
                raise FileExistsError(f"{self.location} already exists")
            return _Upload(self._io.door, self.location, lambda size: setattr(self, "_size", size))

    class DoorFileIO(PyArrowFileIO):
        """The tables' files, through the storage door. PyArrow reads them; writing and deleting are plain requests with a length (the
        door takes no chunked body). The catalog hands out storage settings of its own with a table: they are not used, the door is
        the only way out of the sandbox."""

        def __init__(self, properties=None):
            properties = dict(properties or {})
            self.door = properties["loamz.storage-door"]
            kept = {k: v for k, v in properties.items() if not k.startswith(("s3.", "client."))}
            super().__init__({**kept, **_storage_options(self.door)})

        def new_output(self, location):
            return _Output(self, location)

        def delete(self, location):
            location = location if isinstance(location, str) else location.location
            _request(self.door, "DELETE", location, ok=(200, 204, 404))

    globals()["DoorFileIO"] = DoorFileIO
    return DoorFileIO


def __getattr__(name):
    # PyIceberg finds the FileIO by its name (`py-io-impl`). It is made when first asked for, so a run that never opens a table does not
    # import PyIceberg.
    if name == "DoorFileIO":
        return _door_file_io()
    raise AttributeError(name)
