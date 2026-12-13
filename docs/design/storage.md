# Design: storage

Where the bytes live and how compute reaches them without holding a key. The system around it: [architecture](../architecture/overview.md).
Code: `server/lake` (`objects.rs` the store, `grants.rs` credential vending, `files.rs` the folder store for tests).

## 1. Model (credentials, locations and catalogs on a location built; external objects, a store per location and storage grants planned: 0002 task 5)

```mermaid
flowchart LR
  cred["Credential<br/>keys or a role; a secret"] --> loc["Location<br/>an approved bucket or prefix"]
  loc --> root["Root<br/>one per catalog"]
  root --> obj["Objects<br/>tables, volumes, models"]
  loc -.-> ext["External objects<br/>any path inside the location"]
```

| thing | is | belongs to |
|---|---|---|
| credential | how the server reaches a store: keys or a role. Kept in the vault; the catalog stores only a reference. Never leaves the server. | workspace |
| location | an approved bucket or prefix, using one credential. Locations never overlap. | workspace |
| root | where a catalog's managed objects live, inside a location | catalog |
| managed object | a table, volume or model under its catalog's root; dropping it deletes its files | catalog |
| external object | a table or volume at a path inside a location; dropping it keeps the files | catalog |

A bucket can serve several workspaces through separate prefixes. No object's path may sit inside another object's path, and a path
being deleted is locked.

| grant | on | allows |
|---|---|---|
| `CREATE EXTERNAL LOCATION` | credential | making a location with it |
| `READ FILES`, `WRITE FILES` | location | raw file access under it |
| `CREATE EXTERNAL TABLE`, `CREATE EXTERNAL VOLUME` | location | external objects in it |
| `CREATE MANAGED STORAGE` | location | catalog roots in it |

Each new workspace gets **default storage** on RustFS, so nothing has to be set up (0002 task 3): a catalog made without a location
keeps its data in `<workspace id>/<catalog id>` of the installation's own bucket.

**A catalog on a location** (built): a workspace admin creates the catalog with `location: <name>`, and its root becomes
`<location folder>/<catalog id>` in the location's bucket, read and written with the location's own credential; schemas share it and
tables and volumes get a folder under it. A location that holds a catalog cannot be deleted. There is no extra column: where a catalog is
follows from its `folder` (`loc-<location id>/<catalog id>`).

**The installation's own bucket is not a location.** It is reached one way: a catalog without a location. Registering it, or a folder of
it, as a location is refused (`locations::service::is_own_bucket`): two ways to the same bytes means two credentials and two sets of
rules for them. Stores are compared by host and port, so one store that is reached by two different host names is not noticed.

### Locations that are already in the installation's own bucket

They were allowed until 2026-12-13. They keep working, also for new catalogs on them; nothing is removed before they have been moved.

| Depends on them | What it needs |
|---|---|
| Catalogs, schemas, tables and volumes on such a location | `securables.folder` begins with `loc-<location id>/` |
| Results of statements on them | `runs.result_folder`, the same |
| MLflow artifacts and uploads under their volumes | `mlflow_artifacts.folder`, `mlflow_uploads.folder`, the same |
| `scripts/compute-smoke.py` | moved to a bucket of its own |

The server says at start how many there are. Which ones, and what is on them:

```sql
SELECT l.id, l.workspace_id, l.name, c.endpoint, l.bucket, l.prefix,
       (SELECT COUNT(*) FROM securables s WHERE s.folder LIKE 'loc-' || l.id || '/%') AS objects
  FROM storage_locations l JOIN storage_credentials c ON c.id = l.credential_id
 WHERE l.bucket = '<LOAMZ_DATA_BUCKET>';
```

**Moving one (planned, not built).** No file moves: `loc-<id>/<rest>` and `<location folder>/<rest>` are the same keys in the same bucket,
and a table's metadata names its files by `s3://<bucket>/<location folder>/<rest>` either way. So it is a change of rows, one location at
a time:

1. Back up the database. Stop the compute of the workspace and let its runs and uploads end: their credentials are for the old way.
2. Check that the location's folder is not the folder of a workspace, and that every table's metadata file opens through the server's
   own credential. If one does not, stop here.
3. In one transaction: in the columns above, `loc-<id>/` becomes `<location folder>/`; delete the location; write it to the audit log.
4. Read one table and one volume of each catalog, then start the compute again. To go back, restore the rows from the backup: the files
   were not touched.

When no installation reports such a location any more, the warning at start and this section go.

## 2. Credential vending

```mermaid
sequenceDiagram
  participant C as Compute
  participant G as Governance
  participant V as Vendor
  participant S as Store
  C->>G: access to an object (read or read-write)
  G->>G: authorize, then find the object's path and its location
  G->>V: credentials for this path and operation
  V->>S: STS AssumeRole with a session policy: exact actions, this prefix only
  S-->>V: key, secret, session token, expiry
  V-->>G: cached until shortly before expiry
  G-->>C: short-lived credentials for this one folder
  C->>S: read or write the bytes directly
```

The session policy lists exact actions (`s3:GetObject`, and for writes `s3:PutObject`, `s3:DeleteObject` and the multipart
actions), because some S3-compatible STS servers reject wildcards. It never contains an `Id` element, which RustFS rejects today.

### When access is revoked (planned)

| what | happens |
|---|---|
| new requests | refused at once |
| cached credentials | dropped from the cache |
| credentials already issued | work until they expire, so their lifetime stays short (minutes); a store that supports it revokes them early |
| running work | cancelled if it lost access to an input; results are hidden either way (access is checked again when they are read) |

## 3. Contracts

```mermaid
classDiagram
  class CredentialVendor {
    <<trait>>
    vend(path, operation) Credentials
  }
  class Sts {
    RustFS, AWS S3
    planned, 0002 task 1
  }
  class R2 {
    Cloudflare temp-access-credentials API
    built
  }
  class Store {
    <<enum>>
    Bucket
    Folder (tests)
  }
  class SecretStore {
    <<trait, planned>>
    read(reference) Secret
    write(reference, secret)
  }
  class OpenBao {
    planned
    key-value secrets
  }
  class Files {
    dev and tests
  }
  CredentialVendor <|.. Sts
  CredentialVendor <|.. R2
  SecretStore <|.. OpenBao
  SecretStore <|.. Files
  Sts ..> SecretStore : reads the credential
```

One contract, one implementation per kind of store (the strategy pattern), chosen by the location's credential. R2 has no STS, so it
keeps its own API. **Iceberg remote signing** (the catalog signs each request; the client never holds credentials) is the fallback for
a store with neither, and for the strictest data. Vended credentials are the default.

## 4. Today

One R2 bucket, `loamz-data`, with one prefix per securable id. The server reads the bucket key and an issuer token from OpenBao at start
(`LOAMZ_DATA_BUCKET_*_REF`, references into OpenBao). A run gets
read-only credentials for exactly its tables' folders, valid for its time limit plus five minutes; a job's volume files go through
the API with the job's own token. A folder store exists for tests only.
