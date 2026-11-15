/** Build an MLflow records example from its optional model signature. */
export function invocationSample(signature: unknown): object {
  if (!signature || typeof signature !== "object") return { dataframe_records: [] };
  let inputs = (signature as { inputs?: unknown }).inputs;
  if (typeof inputs === "string") {
    try { inputs = JSON.parse(inputs) as unknown; } catch { return { dataframe_records: [] }; }
  }
  if (!Array.isArray(inputs)) return { dataframe_records: [] };
  const row: Record<string, unknown> = {};
  for (const field of inputs) {
    if (!field || typeof field !== "object") continue;
    const { name, type } = field as { name?: unknown; type?: unknown };
    if (typeof name !== "string" || !name || name === "__proto__") continue;
    row[name] = type === "boolean" ? false : ["integer", "long", "float", "double"].includes(String(type)) ? 0 : "";
  }
  return { dataframe_records: Object.keys(row).length ? [row] : [] };
}
