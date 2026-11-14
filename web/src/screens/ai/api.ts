import { ApiError, get, mlflowRequest, type Kind, type Securable } from "@/api";

async function json<T>(ws: string, method: "GET" | "POST" | "DELETE", path: string, query: Record<string, string> = {}, body?: object): Promise<T> {
  return await (await mlflowRequest(ws, method, path, query, body)).json() as T;
}

export async function resolveCatalogObject(ws: string, id: string, kind: Kind): Promise<{ item: Securable; name: string }> {
  const item = await get(ws, id);
  if (item.kind !== kind) throw new ApiError(404, "This item is not available here.");
  const names = [item.name];
  const seen = new Set([item.id]);
  let parent = item.parent_id;
  while (parent) {
    if (seen.has(parent)) throw new ApiError(0, "The catalog path could not be read.");
    seen.add(parent);
    const ancestor = await get(ws, parent);
    names.unshift(ancestor.name);
    parent = ancestor.parent_id;
  }
  return { item, name: names.join(".") };
}

export async function getExperiment(ws: string, name: string) {
  return json<{ experiment: { experiment_id: string; name: string } }>(
    ws,
    "GET",
    "api/2.0/mlflow/experiments/get-by-name",
    { experiment_name: name },
  );
}

export async function searchRuns(ws: string, experimentId: string) {
  return json<unknown>(
    ws,
    "POST",
    "api/2.0/mlflow/runs/search",
    {},
    { experiment_ids: [experimentId], max_results: 100 },
  );
}

export async function metricHistory(ws: string, runId: string, key: string) {
  return json<unknown>(ws, "GET", "api/2.0/mlflow/metrics/get-history", {
    run_id: runId,
    metric_key: key,
    max_results: "1000",
  });
}

export async function searchTraces(ws: string, experimentId: string) {
  return json<unknown>(
    ws,
    "POST",
    "api/3.0/mlflow/traces/search",
    {},
    {
      locations: [{ type: "MLFLOW_EXPERIMENT", mlflow_experiment: { experiment_id: experimentId } }],
      max_results: 100,
    },
  );
}

export async function listRunFiles(ws: string, path: string) {
  return json<unknown>(ws, "GET", "api/2.0/mlflow-artifacts/artifacts", { path });
}

export async function downloadArtifact(ws: string, path: string): Promise<Blob> {
  const encoded = path.split("/").map(encodeURIComponent).join("/");
  return (await mlflowRequest(ws, "GET", `api/2.0/mlflow-artifacts/artifacts/${encoded}`)).blob();
}

export async function traceArtifact(ws: string, experimentId: string, traceId: string): Promise<unknown> {
  const path = [experimentId, "traces", traceId, "artifacts", "traces.json"].map(encodeURIComponent).join("/");
  return json<unknown>(ws, "GET", `api/2.0/mlflow-artifacts/artifacts/${path}`);
}

export async function registryDetails(ws: string, name: string) {
  const [model, versions] = await Promise.all([
    json<unknown>(ws, "GET", "api/2.0/mlflow/registered-models/get", { name }),
    json<unknown>(ws, "GET", "api/2.0/mlflow/model-versions/search", {
      filter: `name='${name}'`,
      max_results: "100",
    }),
  ]);
  return { model, versions };
}

export async function setPromptAlias(ws: string, name: string, alias: string, version: number) {
  await mlflowRequest(ws, "POST", "api/2.0/mlflow/registered-models/alias", {}, { name, alias, version });
}

export async function deletePromptAlias(ws: string, name: string, alias: string) {
  await mlflowRequest(ws, "DELETE", "api/2.0/mlflow/registered-models/alias", {}, { name, alias });
}
