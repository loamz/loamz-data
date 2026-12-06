#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.11"
# dependencies = ["polars==2.1.0", "pyiceberg[pyarrow]==0.12.0", "numpy==2.5.4"]
# ///
"""The table maintenance job's own logic, against stand-ins for the catalog and the table: scripts/test_maintenance.py"""
import importlib.util
import pathlib
import tempfile
import time
import unittest
import uuid
from contextlib import contextmanager
from types import SimpleNamespace

import polars as pl

SOURCE = pathlib.Path(__file__).parents[1] / "server/server/src/compute/maintenance_job.py"
SPEC = importlib.util.spec_from_file_location("maintenance_job", SOURCE)
maintenance = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(maintenance)

ROWS = pl.DataFrame({"id": [1, 2, 3], "name": ["a", "b", "c"]})


class Table:
    """A table of `files` data files whose rows are ROWS; it records deletes and what a commit would hold."""

    def __init__(self, files):
        self.tasks = [SimpleNamespace(delete_files=[], file=SimpleNamespace(file_path=f"old-{i}", file_size_in_bytes=10)) for i in range(files)]
        self.metadata = SimpleNamespace()
        self.deleted, self.committed = [], None
        self.io = SimpleNamespace(delete=self.deleted.append)

    def spec(self):
        return SimpleNamespace(fields=[])

    def current_snapshot(self):
        return object()

    def scan(self):
        return SimpleNamespace(plan_files=lambda: self.tasks)

    @contextmanager
    def transaction(self):
        removed, added = [], []
        rewrite = SimpleNamespace(delete_data_file=removed.append, append_data_file=added.append)

        @contextmanager
        def overwrite():
            yield rewrite

        yield SimpleNamespace(update_snapshot=lambda: SimpleNamespace(overwrite=overwrite))
        self.committed = (removed, added)


class Lake:
    """Writes the compacted file as `written` (a local Parquet file) whatever it is given."""

    def __init__(self, written):
        self.files = None
        self.folder = tempfile.mkdtemp()
        self.written = written

    def scan(self, table):
        return ROWS.lazy()

    def write(self, metadata, frame):
        path = f"{self.folder}/new.parquet"
        self.written.write_parquet(path)
        return SimpleNamespace(file_path=path)


class CompactTests(unittest.TestCase):
    def test_checksum_does_not_depend_on_row_order(self):
        self.assertEqual(maintenance.checksum(ROWS), maintenance.checksum(ROWS.reverse()))
        self.assertNotEqual(maintenance.checksum(ROWS), maintenance.checksum(ROWS.with_columns(name=pl.lit("x"))))

    def test_a_rewrite_that_changes_the_rows_deletes_its_file_and_commits_nothing(self):
        table, lake = Table(2), Lake(ROWS.head(2))
        with self.assertRaisesRegex(RuntimeError, "compaction changed the table"):
            maintenance.compact(lake, table)
        self.assertEqual(table.deleted, [f"{lake.folder}/new.parquet"])
        self.assertIsNone(table.committed)

    def test_the_same_rows_commit_removing_exactly_the_files_read(self):
        table, lake = Table(3), Lake(ROWS.reverse())
        (rows, _), stats = maintenance.compact(lake, table)
        removed, added = table.committed
        self.assertEqual([f.file_path for f in removed], ["old-0", "old-1", "old-2"])
        self.assertEqual([f.file_path for f in added], [f"{lake.folder}/new.parquet"])
        self.assertEqual((rows, stats), (3, {"files_rewritten": 3, "files_added": 1, "bytes_rewritten": 30}))
        self.assertEqual(table.deleted, [])

    def test_one_file_is_left_alone(self):
        table = Table(1)
        (rows, _), stats = maintenance.compact(Lake(ROWS), table)
        self.assertEqual((rows, stats["files_rewritten"], table.committed), (3, 0, None))


def snapshot(sid, age_s, files):
    """A snapshot `age_s` seconds old whose one manifest names `files`."""
    entries = [SimpleNamespace(data_file=SimpleNamespace(file_path=f)) for f in files]
    manifest = SimpleNamespace(manifest_path=f"s3://b/t/metadata/m{sid}.avro", fetch_manifest_entry=lambda io, discard_deleted: entries)
    return SimpleNamespace(
        snapshot_id=sid,
        timestamp_ms=int((time.time() - age_s) * 1000),
        manifest_list=f"s3://b/t/metadata/snap-{sid}.avro",
        manifests=lambda io: [manifest],
    )


class ExpireTests(unittest.TestCase):
    def test_removes_old_unreferenced_snapshots_and_only_their_own_files(self):
        snapshots = [
            snapshot(1, 3600, ["s3://b/t/data/a.parquet", "s3://b/t/data/shared.parquet"]),
            snapshot(2, 3600, ["s3://b/t/data/tagged.parquet"]),
            snapshot(3, 0, ["s3://b/t/data/shared.parquet", "s3://b/t/data/live.parquet"]),
        ]
        metadata = SimpleNamespace(
            table_uuid=uuid.uuid4(), location="s3://b/t", snapshots=snapshots, current_snapshot_id=3,
            refs={"main": SimpleNamespace(snapshot_id=3), "v1": SimpleNamespace(snapshot_id=2)},
        )
        deleted, commits = [], []
        table = SimpleNamespace(metadata=metadata, io=SimpleNamespace(delete=deleted.append))
        lake = SimpleNamespace(catalog=SimpleNamespace(commit_table=lambda t, requirements, updates: commits.append((requirements, updates))))
        self.assertEqual(maintenance.expire(lake, table, 60), 1)
        (requirements, updates), = commits
        self.assertEqual(updates[0].snapshot_ids, [1])
        self.assertEqual(requirements[1].snapshot_id, 3)
        self.assertEqual(sorted(deleted), ["s3://b/t/data/a.parquet", "s3://b/t/metadata/m1.avro", "s3://b/t/metadata/snap-1.avro"])

    def test_nothing_old_enough_commits_nothing(self):
        metadata = SimpleNamespace(snapshots=[snapshot(1, 0, [])], current_snapshot_id=1, refs={})
        table = SimpleNamespace(metadata=metadata)
        self.assertEqual(maintenance.expire(SimpleNamespace(catalog=None), table, 60), 0)

    def test_files_still_used_are_kept(self):
        self.assertEqual(
            maintenance.paths_to_delete({"old.parquet", "shared.parquet", "old.avro"}, {"shared.parquet", "live.parquet"}),
            ["old.avro", "old.parquet"],
        )

    def test_nothing_outside_the_table_folder_is_deleted(self):
        self.assertEqual(maintenance.inside("s3://b/t/data/x.parquet", "s3://b/t/"), "s3://b/t/data/x.parquet")
        for path in ("s3://b/t-other/x.parquet", "s3://other/t/x.parquet", "s3://b/t/../u/x.parquet", "s3://b/t/data/%2e%2e/x", "s3://b/t"):
            with self.assertRaisesRegex(RuntimeError, "outside the table's folder"):
                maintenance.inside(path, "s3://b/t")


if __name__ == "__main__":
    unittest.main()
