/** A starting request for the Try it box: one row built from the model's signature, or an empty object when the model has none. */
export function invocationExample(signature: unknown): string {
  const blank = "{}";
  if (!signature || typeof signature !== "object") return blank;
  let inputs = (signature as { inputs?: unknown }).inputs;
  if (typeof inputs === "string") {
    try {
      inputs = JSON.parse(inputs) as unknown;
    } catch {
      return blank;
    }
  }
  if (!Array.isArray(inputs)) return blank;
  const row: Record<string, unknown> = {};
  for (const field of inputs) {
    if (!field || typeof field !== "object") continue;
    const { name, type } = field as { name?: unknown; type?: unknown };
    if (typeof name !== "string" || !name || name === "__proto__") continue;
    row[name] = type === "boolean" ? false : ["integer", "long", "float", "double"].includes(String(type)) ? 0 : "";
  }
  const columns = Object.keys(row);
  if (!columns.length) return blank;
  return JSON.stringify({ dataframe_split: { columns, data: [columns.map((c) => row[c])] } }, null, 2);
}
