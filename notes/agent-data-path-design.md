# Getting a governed query into Python

**1 of 2 · What happens today**

A Python fit on 1,000 trips took five SQL pages and 125 MB of reads. The model would receive 12,065 bytes of rows and schema. **Zero bytes reach Python directly.** A model could copy rows into code by hand.

### The gap in Rust

Agents `c854a1f9`, paths under `rs/crates/`. The sandbox starts with `--network=none` (sandbox/src/exec.rs). It has no Data path. In server/src, code.rs can mount a conversation folder, but startup.rs passes platform.uploads(). Data inherits None from platform/mod.rs (see platform/data/mod.rs). Without a mount, sandbox/src/files.rs makes a private workspace.

The old “slice 1 built” socket and meter did not survive the Rust move. **Nothing caps cumulative query result bytes per run.** platform/data/tools.rs returns 50 rows by default, at most 200. tools.rs clips each answer at 20,000 characters. budget.rs limits model tokens.

| Question about nyc.main.trips | Tool B | Store B | Delivery cap B | Store cap B |
|---|---:|---:|---:|---:|
| 1 How many trips? | 78 | 8,544 | 128 | 16,384 |
| 2 First and last pickup? | 225 | 16,350,311 | 256 | 16,384 |
| 3 Missing passenger counts? | 77 | 439,469 | 128 | 16,384 |
| 4 Mean distance in miles? | 81 | 5,024,206 | 128 | 5,500,000 |
| 5 Sum of fares? | 88 | 4,230,250 | 128 | 4,700,000 |
| 6 Trips with a positive tip? | 78 | 3,983,689 | 128 | 4,400,000 |
| 7 Five busiest pickup zones? | 164 | 2,757,108 | 256 | 3,100,000 |
| 8 Trips per passenger count? | 211 | 838,804 | 256 | 950,000 |
| 9 Mean total from zone 132? | 81 | 8,602,864 | 128 | 9,500,000 |
| 10 Top three destinations from 132? | 140 | 5,993,191 | 192 | 6,600,000 |
| 11 Plot mean fare by half-mile | 618 | 8,983,768 | 4,096 | 10,000,000 |
| 12 Which Q7 zone leads on mean tip? | 326 | 9,227,217 | 512 | 10,200,000 |
| 13 Fit fare on distance in Python | 12,065 | 125,316,955 | 24,576 | 28,000,000 |
| 14 All 261 pickup zone counts | 2,803 | 5,514,216 | 8,192 | 3,100,000 |

[Method and SQL](agent-data-path-handoff.md) · January 2025 TLC sample, 3,475,205 trips. Local Polars 2.2.0 on Iceberg. Tool bytes sum compact UTF-8 query answers once. Store bytes sum cold RustFS bodies including metadata and repeats. Q12 includes Q7. Q14 took two calls. I plotted Q11 and fit Q13 locally from the JSON. No live model, sandbox or distributed Nanook run.

Caps are proposed for this fixture. Delivery includes tool replies plus file bytes. Q11, Q13 and Q14 target one export each including its storage read. Q2–3 target later metadata work.

<div style="break-after: page"></div>

## Approved first slice · Query to /workspace

**2 of 2 · Keep the sandbox offline**

Tell the model “Ask for aggregates inline. For plots, group into bins first. For Python or more than 200 rows, request a file with only the columns and rows needed. Read it once. Never paste pages into code.” Keep Q12 inline using the five zone IDs. For Q13 request the first 1,000 qualifying trips in one ordered query.

### Delivery

1. Add `query(output="file")` for conversations. The Rust Agents host submits `export:true` as the user with the run’s catalog scope. Data applies grants, filters and masks before Polars executes. Return **only schema, row count and path** such as `/workspace/q7.arrow`. No previews, tokens or signed links in model output, sandbox or logs.
2. Reuse Data’s Arrow IPC stream. Fetch through the authenticated result endpoint using the Arrow media type. Disable redirects. Recheck Data run detail immediately before publishing. Pin user, organization, workspace, conversation, agent run and Data run. Audit delivery and denial.
3. Propose **8 MiB per agent run**, shared across parallel calls and retries. Atomically reserve declared file size plus reply before GET. Bound the stream, verify length and Arrow schema, and charge partial transfers. Meter inline answers too. On overflow discard staging and request fewer columns or aggregation. Keep the model receipt under 512 B on these examples. Count storage separately at object egress, including export reads.
4. Wire a shared root for Data mode. Switch to a fresh interpreter only after the run receives a file. Mount the private `/workspace` read-only. Ordinary runs retain their conversation variables. The agent is told that file-run variables end with the run. Stage outside the mount, then publish atomically under a host-generated name with no symlink traversal or overwrite. Add PyArrow to sandbox/rootfs/requirements.in for stream reads. Fail closed without this mount.

### Revocation and cleanup

A file is readable until access to the workspace ends. Recheck every source run before each Python call and before releasing output. On denial or failed check, discard pending output, stop the interpreter and delete its workspace. Clean up at run end, including cancellation, and sweep leftovers on restart. Data separately deletes its export on the first sweep more than 24 hours after completion or on cleanup after erasure. Previously released answers remain in the conversation.

### Proof before expansion

Run Q13 through real Agents, Data and offline Python. Verify one masked, filtered export against governed SQL, receipt keys, both byte caps and no credentials. Race two saves against the remaining budget. Revoke SELECT mid-call and verify 404, stopped interpreter, no output or files. Test restart cleanup and Data export retention separately.

Later, certify exact Q2 bounds and complete Q3 null counts. Defer shared caches and persistent handles until reuse warrants reauthorization costs. A second query language, Flight client or sandbox socket adds no value to this transfer.
