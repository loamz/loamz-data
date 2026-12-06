# Compacts a table or expires its old snapshots. Runs as a job with one declared table write: it reaches the catalog and storage only
# through the two doors of its lease (loamz_doors). Polars reads and writes the rows; PyIceberg plans and commits. Nothing here comes
# from the person except the values in SPEC, which the server has checked.
import hashlib
import json
import sys
import time
import urllib.parse


def checksum(frame):
    """The number of rows and a digest of them that does not depend on their order."""
    hashes = frame.hash_rows(seed=0).sort()
    return frame.height, hashlib.sha256(hashes.to_numpy().tobytes()).hexdigest()


def compact(lake, table):
    """Rewrites the table's data files as one, if it has two or more, in one commit that removes exactly the files it read: a commit that
    lands in between keeps its own files. The rows are checked to be the same before anything is committed."""
    import polars as pl

    if table.spec().fields:
        sys.exit("compaction of a partitioned table is not supported yet")
    tasks = list(table.scan().plan_files()) if table.current_snapshot() else []
    if any(task.delete_files for task in tasks):
        sys.exit("this table keeps deleted rows in delete files, which compaction does not rewrite yet")
    old = [task.file for task in tasks]
    frame = lake.scan(table).collect()
    before = checksum(frame)
    stats = {"files_rewritten": 0, "files_added": 0, "bytes_rewritten": 0}
    if len(old) < 2:
        return before, stats
    new = lake.write(table.metadata, frame)
    after = checksum(pl.read_parquet(new.file_path, storage_options=lake.files))
    if before != after:
        table.io.delete(new.file_path)
        raise RuntimeError(f"compaction changed the table: count {before[0]} to {after[0]}, checksum {before[1]} to {after[1]}")
    with table.transaction() as transaction, transaction.update_snapshot().overwrite() as rewrite:
        for data_file in old:
            rewrite.delete_data_file(data_file)
        rewrite.append_data_file(new)
    stats = {
        "files_rewritten": len(old),
        "files_added": 1,
        "bytes_rewritten": sum(data_file.file_size_in_bytes for data_file in old),
    }
    return before, stats


def paths_to_delete(expired_paths, live_paths):
    return sorted(set(expired_paths) - set(live_paths))


def inside(path, location):
    """`path` if it is a file of the table at `location`; nothing outside the table's own folder is ever deleted."""
    root, parsed = urllib.parse.urlsplit(location.rstrip("/")), urllib.parse.urlsplit(path)
    parts = urllib.parse.unquote(parsed.path).split("/")
    if (
        (parsed.scheme, parsed.netloc) != (root.scheme, root.netloc)
        or not parsed.path.startswith(root.path + "/")
        or any(part in (".", "..") for part in parts)
    ):
        raise RuntimeError("an Iceberg file is outside the table's folder")
    return path


def snapshot_files(io, snapshot):
    """Every file a snapshot reaches: its manifest list, its manifests, and the data and delete files they name."""
    paths = {snapshot.manifest_list}
    for manifest in snapshot.manifests(io):
        paths.add(manifest.manifest_path)
        for entry in manifest.fetch_manifest_entry(io, discard_deleted=False):
            paths.add(entry.data_file.file_path)
    return paths


def expire(lake, table, older_than):
    """Removes the snapshots older than `older_than` seconds that no branch or tag points at, then deletes the files only they reached.
    The commit holds only if the table has not changed since it was read."""
    from pyiceberg.table.update import AssertRefSnapshotId, AssertTableUUID, RemoveSnapshotsUpdate

    metadata = table.metadata
    cutoff = time.time_ns() // 1_000_000 - older_than * 1000
    protected = {ref.snapshot_id for ref in metadata.refs.values()} | {metadata.current_snapshot_id}
    remove = [s for s in metadata.snapshots if s.snapshot_id not in protected and s.timestamp_ms < cutoff]
    if not remove:
        return 0
    removed = {s.snapshot_id for s in remove}
    keep = [s for s in metadata.snapshots if s.snapshot_id not in removed]
    expired = set().union(*(snapshot_files(table.io, s) for s in remove))
    live = set().union(*(snapshot_files(table.io, s) for s in keep))
    main = metadata.refs.get("main")
    lake.catalog.commit_table(
        table,
        (
            AssertTableUUID(uuid=metadata.table_uuid),
            AssertRefSnapshotId(ref="main", snapshot_id=main.snapshot_id if main else None),
        ),
        (RemoveSnapshotsUpdate(snapshot_ids=sorted(removed)),),
    )
    for path in paths_to_delete(expired, live):
        table.io.delete(inside(path, metadata.location))
    return len(remove)


def main():
    spec = json.loads(bytes.fromhex("__SPEC__").decode())
    catalog, schema, name = spec["target"].split(".")
    sys.path.insert(0, "/inputs/job")
    import loamz_doors

    lake = loamz_doors.Lake(spec["workspace"], catalog)
    table = lake.catalog.load_table(f"{schema}.{name}")
    if spec["action"] == "compact":
        (rows, digest), stats = compact(lake, table)
        print(json.dumps({"action": "compact", "rows": rows, "checksum": digest, **stats}))
    else:
        removed = expire(lake, table, spec["older_than"])
        print(json.dumps({"action": "expire", "snapshots_removed": removed}))


if __name__ == "__main__":
    main()
