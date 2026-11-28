# Serving

Serving puts a registered model behind an HTTPS endpoint. It is under Models in the sidebar and is open to engineers and admins.

## Endpoints

The list shows each endpoint's state, model and version (`v3`) or alias (`@champion`), compute, and the last 24 hours: requests, errors and p95 latency. Filter by name; select a row to open it.

| State | Meaning |
|---|---|
| Stopped | Nothing is running. |
| Starting | A run is queued or loading the model. It stays here until a runner reports that the model is serving. |
| Ready | The model is serving requests. |
| Failed | The run ended before the endpoint was stopped. Start it again, or Stop to clear it. |

## Create an endpoint

**Create endpoint** asks for:

- the schema and a name (it is a catalog object, `catalog.schema.name`);
- the registered model, and one version or one alias (an alias is followed each time the endpoint starts);
- the compute: any machine of the workspace, or one by name. A serverless SQL warehouse cannot serve a model;
- memory, CPUs, minutes of idleness before it stops, and the minimum instances (0 stops it when idle, 1 keeps it running once started);
- up to eight workspace secrets. Each reaches the model as `LOAMZ_SECRET_<NAME>`. The console never shows a secret's value.

If the server refuses the definition, its reason is shown in the dialog. A new endpoint is stopped.

## Open an endpoint

- **Overview**: the state, the last request, the 24 hour numbers, and the saved definition. While an endpoint is starting the page looks again every five seconds.
- **Start** and **Stop** are for the endpoint's owner and workspace admins (the MODIFY right). **Edit** changes a stopped endpoint; only its owner can change the model or its secrets.
- **Try it**: send one JSON object (`dataframe_split`, `dataframe_records` or `inputs`) and see the status, the time and the answer. Sending to a stopped endpoint wakes it and can take up to 60 seconds. A `503` means the model server is still starting or unavailable; a `504` means a ready model did not answer in time.
- **Logs**: the tail of the output the runner has saved for the current run. It shows what the runner has reported so far, not a live stream, and only the endpoint's owner can read it.
- **Access**: who may see and call it (EXECUTE), start, stop and change it (MODIFY), and manage access (MANAGE).

**Drop** (the menu beside Edit) deletes the endpoint. The registered model is not touched.
