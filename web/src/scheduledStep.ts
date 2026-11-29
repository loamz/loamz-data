import * as api from "@/api";

/** A pipeline's name from any words: lowercase letters, digits and underscores, starting with a letter. */
export function pipelineName(...words: string[]): string {
  const name = words.join("_").toLowerCase().replace(/[^a-z0-9_]+/g, "_").replace(/^[^a-z]+/, "");
  return name.slice(0, 63) || "job";
}

/** Scheduled work is a pipeline: this makes one of a single step, in the schema named `catalog.schema`. */
export async function createScheduledStep(
  ws: string,
  schema: string,
  name: string,
  cron: string,
  step: api.PipelineStep,
): Promise<{ id: string }> {
  const [catalogName, schemaName] = schema.split(".");
  const catalog = (await api.list(ws, "")).find((c) => c.name === catalogName);
  const found = catalog && (await api.list(ws, catalog.id)).find((s) => s.name === schemaName);
  if (!found) throw new Error(`There is no schema ${schema} that you can use.`);
  return await api.createPipeline(ws, found.id, name, { schedule: cron, steps: [step] });
}
