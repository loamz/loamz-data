import { ApiError, type KnowledgeDefinition, type KnowledgeResult } from "@/api";

export interface KnowledgeItem {
  id: string;
  name: string;
  parent_id: string;
  definition: KnowledgeDefinition;
  indexed_ms: number | null;
  size_bytes: number | null;
  state: string;
}

const initial: KnowledgeItem = {
  id: "mock-policies", name: "policies", parent_id: "mock-schema", indexed_ms: null, size_bytes: null, state: "Not indexed",
  definition: { description: "Team policies", sources: [{ kind: "volume", path: "company.docs.files/policies", globs: ["**/*.md"] }], strategies: [{ kind: "tree" }], refresh: { mode: "manual" } },
};
let items: KnowledgeItem[] = [structuredClone(initial)];
export const mockKnowledge = {
  list: async () => structuredClone(items),
  get: async (id: string) => {
    const item = items.find((i) => i.id === id);
    if (!item) throw new ApiError(404, "This knowledge base is not available to you.");
    return structuredClone(item);
  },
  create: async (name: string, parent_id: string, definition: KnowledgeDefinition) => {
    const item = { id: `mock-${crypto.randomUUID()}`, name, parent_id, definition: structuredClone(definition), indexed_ms: null, size_bytes: null, state: "Not indexed" };
    items = [...items, item];
    return item;
  },
  save: async (id: string, definition: KnowledgeDefinition) => {
    items = items.map((item) => item.id === id ? { ...item, definition: structuredClone(definition) } : item);
  },
  index: async (id: string) => { items = items.map((item) => item.id === id ? { ...item, state: "Ready", indexed_ms: Date.now() } : item); },
  search: async (query: string, strategy: string): Promise<KnowledgeResult[]> => query.trim() ? [{ text: "This is an example result from the mock knowledge base.", source: "company.docs.files", path: "policies/handbook.md", section: "Handbook", score: 0.92, strategy: strategy === "auto" ? "tree" : strategy }] : [],
  outline: async () => [{ node_id: "intro", title: "Introduction", level: 1 }, { node_id: "policy", title: "Policy", level: 2 }],
  section: async () => "Example section from the mock knowledge base.",
};
