import type { PipelineDefinition, PipelineStep } from "../api";

export type PipelineRunState = "queued" | "running" | "success" | "failed";
export type PipelineStepState = "none" | "queued" | "running" | "success" | "failed" | "upstream_failed" | "skipped";
export type PipelineTrigger = "manual" | "schedule" | "api";

export interface PipelineLastRun {
  id: string;
  state: PipelineRunState;
  started_ms: number;
  duration_ms: number;
}

export interface PipelineSummary {
  id: string;
  name: string;
  path: string;
  description?: string;
  owner: string;
  schedule: string | null;
  paused: boolean;
  steps: number;
  last_run: PipelineLastRun | null;
  next_run_ms: number | null;
}

export interface PipelineStepRun {
  id: string;
  state: PipelineStepState;
  loamz_run_id: string | null;
  tries: number;
  started_ms?: number | null;
  finished_ms?: number | null;
}

export interface PipelineRun {
  id: string;
  state: PipelineRunState;
  trigger: PipelineTrigger;
  started_ms: number;
  finished_ms?: number | null;
  duration_ms: number;
  steps: PipelineStepRun[];
}

export interface PipelineDetail {
  id: string;
  name: string;
  path: string;
  owner: string;
  schedule: string | null;
  paused: boolean;
  definition: PipelineDefinition;
}

export function isMockEnabled(): boolean {
  if (typeof window === "undefined") return false;
  try {
    return new URLSearchParams(window.location.search).get("mock") === "1";
  } catch {
    return false;
  }
}

// Seed mock data
const SEED_PIPELINES: PipelineDetail[] = [
  {
    id: "p-daily-orders-001",
    name: "daily_orders",
    path: "nyc.main.daily_orders",
    owner: "usr_ops_lead",
    schedule: "0 2 * * *",
    paused: false,
    definition: {
      description: "Orders: load raw files, summarise by region, and generate executive report",
      schedule: "0 2 * * *",
      steps: [
        {
          id: "load_orders",
          kind: "import",
          file: "nyc.main.uploads/raw/orders.csv",
          target: "nyc.main.orders",
          mode: "replace",
        },
        {
          id: "by_region",
          kind: "sql",
          needs: ["load_orders"],
          sql: "SELECT region, count(*) as count, sum(amount) as revenue FROM nyc.main.orders GROUP BY region",
        },
        {
          id: "enrich_metrics",
          kind: "sql",
          needs: ["load_orders"],
          sql: "SELECT customer_tier, avg(amount) as avg_order FROM nyc.main.orders GROUP BY customer_tier",
        },
        {
          id: "report",
          kind: "job",
          needs: ["by_region", "enrich_metrics"],
          retries: 1,
          file: "nyc.main.uploads/pipeline/report.py",
          output: "nyc.main.results",
        },
      ],
    },
  },
  {
    id: "p-churn-model-002",
    name: "customer_churn_daily",
    path: "nyc.main.customer_churn_daily",
    owner: "usr_data_scientist",
    schedule: "0 4 * * 1-5",
    paused: true,
    definition: {
      description: "Nightly customer churn scoring and risk classification",
      schedule: "0 4 * * 1-5",
      steps: [
        {
          id: "extract_features",
          kind: "sql",
          sql: "SELECT * FROM nyc.main.customer_activity WHERE event_date >= current_date() - 30",
        },
        {
          id: "score_model",
          kind: "job",
          needs: ["extract_features"],
          retries: 2,
          file: "nyc.main.uploads/models/churn_score.py",
          output: "nyc.main.scores",
        },
        {
          id: "export_churn_alerts",
          kind: "import",
          needs: ["score_model"],
          file: "nyc.main.scores/high_risk.csv",
          target: "nyc.main.churn_alerts",
          mode: "append",
        },
      ],
    },
  },
  {
    id: "p-sensors-stream-003",
    name: "sensor_aggregates",
    path: "nyc.iot.sensor_aggregates",
    owner: "usr_iot_admin",
    schedule: "*/15 * * * *",
    paused: false,
    definition: {
      description: "15-minute rolling window aggregation for telemetry readings",
      schedule: "*/15 * * * *",
      steps: [
        {
          id: "stage_readings",
          kind: "sql",
          sql: "INSERT INTO nyc.iot.staged_readings SELECT * FROM nyc.iot.raw_readings WHERE processed = false",
        },
        {
          id: "aggregate_windows",
          kind: "sql",
          needs: ["stage_readings"],
          sql: "SELECT device_id, date_trunc('minute', ts) as win, avg(temp), max(vibration) FROM nyc.iot.staged_readings GROUP BY 1, 2",
        },
      ],
    },
  },
];

const NOW = Date.now();
const HOUR = 3600 * 1000;
const MINUTE = 60 * 1000;

function makeSeedRuns(pipelineId: string): PipelineRun[] {
  if (pipelineId === "p-daily-orders-001") {
    return [
      {
        id: "run-ord-05",
        state: "success",
        trigger: "schedule",
        started_ms: NOW - 2 * HOUR,
        finished_ms: NOW - 2 * HOUR + 42 * 1000,
        duration_ms: 42000,
        steps: [
          { id: "load_orders", state: "success", loamz_run_id: "rn-loamz-101", tries: 1, started_ms: NOW - 2 * HOUR, finished_ms: NOW - 2 * HOUR + 12000 },
          { id: "by_region", state: "success", loamz_run_id: "rn-loamz-102", tries: 1, started_ms: NOW - 2 * HOUR + 12200, finished_ms: NOW - 2 * HOUR + 26000 },
          { id: "enrich_metrics", state: "success", loamz_run_id: "rn-loamz-103", tries: 1, started_ms: NOW - 2 * HOUR + 12200, finished_ms: NOW - 2 * HOUR + 28000 },
          { id: "report", state: "success", loamz_run_id: "rn-loamz-104", tries: 1, started_ms: NOW - 2 * HOUR + 28200, finished_ms: NOW - 2 * HOUR + 42000 },
        ],
      },
      {
        id: "run-ord-04",
        state: "failed",
        trigger: "manual",
        started_ms: NOW - 14 * HOUR,
        finished_ms: NOW - 14 * HOUR + 31 * 1000,
        duration_ms: 31000,
        steps: [
          { id: "load_orders", state: "success", loamz_run_id: "rn-loamz-091", tries: 1, started_ms: NOW - 14 * HOUR, finished_ms: NOW - 14 * HOUR + 11000 },
          { id: "by_region", state: "failed", loamz_run_id: "rn-loamz-092", tries: 2, started_ms: NOW - 14 * HOUR + 11200, finished_ms: NOW - 14 * HOUR + 31000 },
          { id: "enrich_metrics", state: "success", loamz_run_id: "rn-loamz-093", tries: 1, started_ms: NOW - 14 * HOUR + 11200, finished_ms: NOW - 14 * HOUR + 25000 },
          { id: "report", state: "upstream_failed", loamz_run_id: null, tries: 0 },
        ],
      },
      {
        id: "run-ord-03",
        state: "success",
        trigger: "schedule",
        started_ms: NOW - 26 * HOUR,
        finished_ms: NOW - 26 * HOUR + 38 * 1000,
        duration_ms: 38000,
        steps: [
          { id: "load_orders", state: "success", loamz_run_id: "rn-loamz-081", tries: 1, started_ms: NOW - 26 * HOUR, finished_ms: NOW - 26 * HOUR + 10000 },
          { id: "by_region", state: "success", loamz_run_id: "rn-loamz-082", tries: 1, started_ms: NOW - 26 * HOUR + 10200, finished_ms: NOW - 26 * HOUR + 22000 },
          { id: "enrich_metrics", state: "success", loamz_run_id: "rn-loamz-083", tries: 1, started_ms: NOW - 26 * HOUR + 10200, finished_ms: NOW - 26 * HOUR + 24000 },
          { id: "report", state: "success", loamz_run_id: "rn-loamz-084", tries: 1, started_ms: NOW - 26 * HOUR + 24200, finished_ms: NOW - 26 * HOUR + 38000 },
        ],
      },
      {
        id: "run-ord-02",
        state: "success",
        trigger: "schedule",
        started_ms: NOW - 50 * HOUR,
        finished_ms: NOW - 50 * HOUR + 45 * 1000,
        duration_ms: 45000,
        steps: [
          { id: "load_orders", state: "success", loamz_run_id: "rn-loamz-071", tries: 1, started_ms: NOW - 50 * HOUR, finished_ms: NOW - 50 * HOUR + 14000 },
          { id: "by_region", state: "success", loamz_run_id: "rn-loamz-072", tries: 1, started_ms: NOW - 50 * HOUR + 14200, finished_ms: NOW - 50 * HOUR + 29000 },
          { id: "enrich_metrics", state: "success", loamz_run_id: "rn-loamz-073", tries: 1, started_ms: NOW - 50 * HOUR + 14200, finished_ms: NOW - 50 * HOUR + 30000 },
          { id: "report", state: "success", loamz_run_id: "rn-loamz-074", tries: 1, started_ms: NOW - 50 * HOUR + 30200, finished_ms: NOW - 50 * HOUR + 45000 },
        ],
      },
      {
        id: "run-ord-01",
        state: "success",
        trigger: "api",
        started_ms: NOW - 74 * HOUR,
        finished_ms: NOW - 74 * HOUR + 40 * 1000,
        duration_ms: 40000,
        steps: [
          { id: "load_orders", state: "success", loamz_run_id: "rn-loamz-061", tries: 1, started_ms: NOW - 74 * HOUR, finished_ms: NOW - 74 * HOUR + 11000 },
          { id: "by_region", state: "success", loamz_run_id: "rn-loamz-062", tries: 1, started_ms: NOW - 74 * HOUR + 11200, finished_ms: NOW - 74 * HOUR + 25000 },
          { id: "enrich_metrics", state: "success", loamz_run_id: "rn-loamz-063", tries: 1, started_ms: NOW - 74 * HOUR + 11200, finished_ms: NOW - 74 * HOUR + 27000 },
          { id: "report", state: "success", loamz_run_id: "rn-loamz-064", tries: 1, started_ms: NOW - 74 * HOUR + 27200, finished_ms: NOW - 74 * HOUR + 40000 },
        ],
      },
    ];
  }
  if (pipelineId === "p-churn-model-002") {
    return [
      {
        id: "run-churn-01",
        state: "failed",
        trigger: "manual",
        started_ms: NOW - 3 * HOUR,
        finished_ms: NOW - 3 * HOUR + 18 * 1000,
        duration_ms: 18000,
        steps: [
          { id: "extract_features", state: "success", loamz_run_id: "rn-loamz-201", tries: 1, started_ms: NOW - 3 * HOUR, finished_ms: NOW - 3 * HOUR + 10000 },
          { id: "score_model", state: "failed", loamz_run_id: "rn-loamz-202", tries: 2, started_ms: NOW - 3 * HOUR + 10200, finished_ms: NOW - 3 * HOUR + 18000 },
          { id: "export_churn_alerts", state: "skipped", loamz_run_id: null, tries: 0 },
        ],
      },
    ];
  }
  return [
    {
      id: "run-sensor-01",
      state: "running",
      trigger: "schedule",
      started_ms: NOW - 2 * MINUTE,
      finished_ms: null,
      duration_ms: 120000,
      steps: [
        { id: "stage_readings", state: "success", loamz_run_id: "rn-loamz-301", tries: 1, started_ms: NOW - 2 * MINUTE, finished_ms: NOW - MINUTE },
        { id: "aggregate_windows", state: "running", loamz_run_id: "rn-loamz-302", tries: 1, started_ms: NOW - MINUTE, finished_ms: null },
      ],
    },
  ];
}

class PipelineStore {
  private pipelines: Map<string, PipelineDetail> = new Map();
  private runs: Map<string, PipelineRun[]> = new Map();

  constructor() {
    this.reset();
  }

  reset() {
    this.pipelines.clear();
    this.runs.clear();
    for (const p of SEED_PIPELINES) {
      this.pipelines.set(p.id, { ...p, definition: { ...p.definition, steps: [...p.definition.steps] } });
      this.runs.set(p.id, makeSeedRuns(p.id));
    }
  }

  list(q?: string, stateFilter?: string, limit = 50): PipelineSummary[] {
    const res: PipelineSummary[] = [];
    const query = (q ?? "").toLowerCase().trim();

    for (const p of this.pipelines.values()) {
      if (query && !p.name.toLowerCase().includes(query) && !p.path.toLowerCase().includes(query) && !(p.definition.description ?? "").toLowerCase().includes(query)) {
        continue;
      }
      if (stateFilter === "active" && p.paused) continue;
      if (stateFilter === "paused" && !p.paused) continue;

      const pRuns = this.runs.get(p.id) ?? [];
      const latest = pRuns[0] ?? null;
      const lastRun: PipelineLastRun | null = latest
        ? {
            id: latest.id,
            state: latest.state,
            started_ms: latest.started_ms,
            duration_ms: latest.duration_ms,
          }
        : null;

      res.push({
        id: p.id,
        name: p.name,
        path: p.path,
        description: p.definition.description,
        owner: p.owner,
        schedule: p.schedule,
        paused: p.paused,
        steps: p.definition.steps.length,
        last_run: lastRun,
        next_run_ms: p.paused || !p.schedule ? null : Date.now() + 4 * HOUR,
      });

      if (res.length >= limit) break;
    }
    return res;
  }

  get(id: string): PipelineDetail | null {
    const p = this.pipelines.get(id);
    return p ? JSON.parse(JSON.stringify(p)) : null;
  }

  getRuns(id: string, limit = 30, before_ms?: number): PipelineRun[] {
    const list = this.runs.get(id) ?? [];
    let filtered = list;
    if (before_ms) {
      filtered = filtered.filter((r) => r.started_ms < before_ms);
    }
    return JSON.parse(JSON.stringify(filtered.slice(0, limit)));
  }

  run(id: string): { id: string } {
    const p = this.pipelines.get(id);
    if (!p) throw new Error("Pipeline not found");
    if (p.paused) {
      const err = new Error("Pipeline is paused; unpause to run");
      (err as any).status = 409;
      throw err;
    }

    const runId = `run-manual-${Date.now().toString(36)}`;
    const steps: PipelineStepRun[] = p.definition.steps.map((s, idx) => ({
      id: s.id,
      state: idx === 0 ? "running" : "queued",
      loamz_run_id: idx === 0 ? `rn-loamz-${Date.now().toString(36)}` : null,
      tries: 1,
      started_ms: idx === 0 ? Date.now() : null,
      finished_ms: null,
    }));

    const newRun: PipelineRun = {
      id: runId,
      state: "running",
      trigger: "manual",
      started_ms: Date.now(),
      finished_ms: null,
      duration_ms: 0,
      steps,
    };

    const existing = this.runs.get(id) ?? [];
    this.runs.set(id, [newRun, ...existing]);

    // Schedule simulated completion in 3 seconds
    setTimeout(() => {
      const r = this.runs.get(id)?.find((x) => x.id === runId);
      if (r && r.state === "running") {
        r.state = "success";
        r.finished_ms = Date.now();
        r.duration_ms = r.finished_ms - r.started_ms;
        for (const s of r.steps) {
          s.state = "success";
          s.loamz_run_id = s.loamz_run_id ?? `rn-loamz-${Date.now().toString(36)}`;
          s.finished_ms = Date.now();
        }
      }
    }, 3000);

    return { id: runId };
  }

  cancel(id: string, runId: string): void {
    const list = this.runs.get(id);
    if (!list) return;
    const r = list.find((x) => x.id === runId);
    if (r && (r.state === "running" || r.state === "queued")) {
      r.state = "failed";
      r.finished_ms = Date.now();
      r.duration_ms = r.finished_ms - r.started_ms;
      for (const s of r.steps) {
        if (s.state === "running" || s.state === "queued") {
          s.state = "skipped";
        }
      }
    }
  }

  retryStep(id: string, runId: string, stepId: string): void {
    const list = this.runs.get(id);
    if (!list) return;
    const r = list.find((x) => x.id === runId);
    if (!r) return;

    const s = r.steps.find((x) => x.id === stepId);
    if (!s) return;

    s.state = "running";
    s.tries += 1;
    s.started_ms = Date.now();
    s.finished_ms = null;
    s.loamz_run_id = `rn-retry-${Date.now().toString(36)}`;
    r.state = "running";

    // Simulate step retry completion
    setTimeout(() => {
      if (s.state === "running") {
        s.state = "success";
        s.finished_ms = Date.now();
        // check if all steps succeeded
        if (r.steps.every((x) => x.state === "success")) {
          r.state = "success";
          r.finished_ms = Date.now();
          r.duration_ms = r.finished_ms - r.started_ms;
        }
      }
    }, 1500);
  }

  pause(id: string): void {
    const p = this.pipelines.get(id);
    if (p) {
      p.paused = true;
    }
  }

  resume(id: string): void {
    const p = this.pipelines.get(id);
    if (p) {
      p.paused = false;
    }
  }

  save(id: string, def: PipelineDefinition): void {
    const p = this.pipelines.get(id);
    if (!p) throw new Error("Pipeline not found");
    p.definition = JSON.parse(JSON.stringify(def));
    p.schedule = def.schedule ?? null;
  }

  create(name: string, def: PipelineDefinition, parent_id = "schema_main"): PipelineDetail {
    const id = `p-${name.replaceAll("_", "-")}-${Date.now().toString(36)}`;
    const detail: PipelineDetail = {
      id,
      name,
      path: `nyc.main.${name}`,
      owner: "usr_current",
      schedule: def.schedule ?? null,
      paused: false,
      definition: JSON.parse(JSON.stringify(def)),
    };
    this.pipelines.set(id, detail);
    this.runs.set(id, []);
    return detail;
  }

  drop(id: string): void {
    this.pipelines.delete(id);
    this.runs.delete(id);
  }

  changeOwner(id: string, newOwner: string): void {
    const p = this.pipelines.get(id);
    if (p) p.owner = newOwner;
  }
}

export const mockStore = new PipelineStore();
