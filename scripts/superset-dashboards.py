#!/usr/bin/env python3
"""Export or restore native dashboard bundles over Superset's loopback API.

Run as a deployment operator on the Superset host. Only import reviewed bundles.
Uses the Superset virtualenv for HTTP and YAML.
"""
import argparse
import io
import json
import os
from pathlib import Path
from urllib.parse import urlsplit
from zipfile import BadZipFile, ZipFile

import requests
import yaml
from loamz_superset.security import SERVICE_PERSON, SERVICE_WORKSPACE, sign

MAX_ARCHIVE = 8 * 1024 * 1024


def documents(data):
    if len(data) > MAX_ARCHIVE:
        raise ValueError("dashboard bundle is too large")
    with ZipFile(io.BytesIO(data)) as bundle:
        entries = [entry for entry in bundle.infolist() if not entry.is_dir()]
        if len(entries) > 256 or sum(entry.file_size for entry in entries) > MAX_ARCHIVE:
            raise ValueError("expanded dashboard bundle is too large")
        docs = {}
        root = None
        for entry in entries:
            parts = entry.filename.split("/")
            if any(part in ("", ".", "..") for part in parts) or "\\" in entry.filename:
                raise ValueError("invalid dashboard bundle path")
            if root is None:
                root = parts[0]
            if parts[0] != root:
                raise ValueError("dashboard bundle must have a single root")
            relative = "/".join(parts[1:])
            asset_depth = {"databases": 3, "datasets": 4, "charts": 3, "dashboards": 3, "themes": 3}
            if relative not in {"metadata.yaml", "tags.yaml"} and (
                len(parts) < 3 or asset_depth.get(parts[1]) != len(parts) or not relative.endswith(".yaml")
            ):
                raise ValueError(f"unsupported dashboard bundle entry: {relative}")
            if relative in docs:
                raise ValueError("duplicate dashboard bundle entry")
            document = yaml.safe_load(bundle.read(entry))
            if not isinstance(document, dict):
                raise ValueError("invalid dashboard asset")
            docs[relative] = document
        return docs


def workspace_bundle(data, workspace, database_uuid):
    docs = documents(data)
    databases = [doc for name, doc in docs.items() if name.startswith("databases/")]
    if len(databases) != 1:
        raise ValueError("every bundle must use exactly one workspace database")
    database = databases[0]
    uri = urlsplit(database.get("sqlalchemy_uri", ""))
    if (database.get("database_name") != f"loamz-{workspace}" or str(database.get("uuid")) != database_uuid
            or uri.scheme != "loamz" or uri.username != workspace or uri.password is not None):
        raise ValueError("bundle database does not match the destination workspace database")
    if not any(name.startswith("dashboards/") for name in docs):
        raise ValueError("bundle has no dashboard")
    for name, doc in docs.items():
        if name.startswith("datasets/") and str(doc.get("database_uuid")) != database_uuid:
            raise ValueError("a dataset names a different database")
    return docs


def api(base, method, path, **kwargs):
    headers = {"X-Loamz-Identity": sign(SERVICE_PERSON, SERVICE_WORKSPACE)}
    with requests.Session() as client:
        client.trust_env = False
        with client.request(method, base + "/api/v1/" + path, headers=headers, stream=True,
                            timeout=(3, 105), allow_redirects=False, **kwargs) as response:
            if response.status_code not in (200, 201):
                raise ValueError(f"Superset {path} returned HTTP {response.status_code}")
            data = bytearray()
            for chunk in response.iter_content(65536):
                data.extend(chunk)
                if len(data) > MAX_ARCHIVE:
                    raise ValueError("Superset response is too large")
            return bytes(data)


def database_for(base, workspace):
    query = f"(filters:!((col:database_name,opr:eq,value:'loamz-{workspace}')),columns:!(id,uuid,database_name))"
    listing = json.loads(api(base, "GET", "database/", params={"q": query}))["result"]
    if len(listing) != 1 or listing[0]["database_name"] != f"loamz-{workspace}":
        raise ValueError("open Dashboards in the workspace to provision its database")
    return str(listing[0]["uuid"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--url", default="http://127.0.0.1:8097/superset-ui")
    parser.add_argument("--workspace", required=True)
    parser.add_argument("--door-key-file", type=Path, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    export = commands.add_parser("export")
    export.add_argument("file", type=Path)
    export.add_argument("ids", nargs="+", type=int)
    restore = commands.add_parser("import")
    restore.add_argument("file", type=Path)
    args = parser.parse_args()
    base = args.url.rstrip("/")
    url = urlsplit(base)
    if (url.scheme != "http" or url.hostname != "127.0.0.1" or url.username is not None
            or url.query or url.fragment or url.path not in {"/superset-ui", "/superset"}):
        parser.error("--url must be the loopback Superset URL")
    if not args.workspace or not all(c.isascii() and (c.isalnum() or c == "-") for c in args.workspace):
        parser.error("invalid workspace id")
    os.environ["LOAMZ_DOOR_KEY_FILE"] = str(args.door_key_file)
    try:
        uuid = database_for(base, args.workspace)
        if args.command == "export":
            ids = ",".join(str(value) for value in args.ids)
            data = api(base, "GET", "dashboard/export/", params={"q": f"!({ids})"})
            workspace_bundle(data, args.workspace, uuid)
            with args.file.open("xb") as output:
                output.write(data)
            print(f"Exported {len(set(args.ids))} dashboard IDs")
        else:
            with args.file.open("rb") as source:
                data = source.read(MAX_ARCHIVE + 1)
            workspace_bundle(data, args.workspace, uuid)
            api(base, "POST", "dashboard/import/", files={"formData": ("dashboards.zip", data, "application/zip")},
                data={"overwrite": "true", "overwrite_all": "false"})
            print("Imported dashboards by UUID")
    except (BadZipFile, ValueError, KeyError, OSError, yaml.YAMLError, requests.RequestException) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
