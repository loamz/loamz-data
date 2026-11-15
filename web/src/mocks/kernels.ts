// Mock layer for notebook kernels when ?mock=1.
// Emulates the kernel lifecycle API: list, start, get, stop, restart, interrupt.

export type KernelState = "starting" | "idle" | "busy" | "stopped";

export interface Kernel {
  id: string;
  workspace_id: string;
  compute: string;
  compute_name?: string;
  state: KernelState;
  created_at_ms: number;
  last_activity_ms: number;
  environment?: string;
}

export const mock = (): boolean => {
  if (typeof location !== "undefined" && new URLSearchParams(location.search).get("mock") === "1") {
    return true;
  }
  if (typeof window !== "undefined" && (window as unknown as { __LOAMZ_MOCK__?: boolean }).__LOAMZ_MOCK__) {
    return true;
  }
  return false;
};

const initialKernels: Kernel[] = [
  {
    id: "k-preview-idle",
    workspace_id: "preview",
    compute: "c-prod",
    compute_name: "prod-warehouse",
    state: "idle",
    created_at_ms: Date.now() - 3600_000,
    last_activity_ms: Date.now() - 180_000,
  },
  {
    id: "k-preview-busy",
    workspace_id: "preview",
    compute: "c-gpu",
    compute_name: "gpu-node-01",
    state: "busy",
    created_at_ms: Date.now() - 1800_000,
    last_activity_ms: Date.now() - 10_000,
  },
];

let kernels: Kernel[] = [...initialKernels];

export function mockListKernels(ws?: string): Kernel[] {
  if (!ws || ws === "preview") return [...kernels];
  return kernels.filter((k) => k.workspace_id === ws);
}

export function mockGetKernel(id: string): Kernel {
  const found = kernels.find((k) => k.id === id);
  if (!found) throw new Error(`Kernel ${id} not found`);
  return { ...found };
}

export function mockStartKernel(ws: string, compute: string, environment?: string, computeName?: string): Kernel {
  const now = Date.now();
  const id = `k-mock-${Math.random().toString(36).slice(2, 9)}`;
  const k: Kernel = {
    id,
    workspace_id: ws,
    compute,
    compute_name: computeName ?? compute,
    state: "idle",
    created_at_ms: now,
    last_activity_ms: now,
    environment,
  };
  kernels.unshift(k);
  return { ...k };
}

export function mockStopKernel(id: string): void {
  const found = kernels.find((k) => k.id === id);
  if (!found) throw new Error(`Kernel ${id} not found`);
  found.state = "stopped";
  found.last_activity_ms = Date.now();
}

export function mockInterruptKernel(id: string): void {
  const found = kernels.find((k) => k.id === id);
  if (!found) throw new Error(`Kernel ${id} not found`);
  if (found.state === "busy") {
    found.state = "idle";
    found.last_activity_ms = Date.now();
  }
}

export function mockRestartKernel(id: string): Kernel {
  const found = kernels.find((k) => k.id === id);
  if (!found) throw new Error(`Kernel ${id} not found`);
  found.state = "idle";
  found.last_activity_ms = Date.now();
  return { ...found };
}

export function mockResetKernels(): void {
  kernels = [...initialKernels];
}

/** Standard initial Jupyter notebook template (.ipynb v4) */
export function standardNotebookTemplate(title?: string): string {
  const cleanTitle = (title ?? "Notebook").replace(/\.ipynb$/i, "");
  return JSON.stringify(
    {
      cells: [
        {
          cell_type: "markdown",
          metadata: {},
          source: [
            `# ${cleanTitle}\n`,
            "\n",
            "Welcome to your Loamz notebook. Connect to Loamz compute to execute SQL and Python.\n",
          ],
        },
        {
          cell_type: "code",
          execution_count: null,
          metadata: {},
          outputs: [],
          source: [
            "import loamz\n",
            "\n",
            "# Query Iceberg tables through Loamz\n",
            "df = loamz.sql(\"SELECT 1 AS ready\")\n",
            "df\n",
          ],
        },
      ],
      metadata: {
        language_info: {
          name: "python",
        },
        kernelspec: {
          display_name: "Python 3 (Loamz)",
          language: "python",
          name: "python3",
        },
      },
      nbformat: 4,
      nbformat_minor: 5,
    },
    null,
    1,
  );
}
