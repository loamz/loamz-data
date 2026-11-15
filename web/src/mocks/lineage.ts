// Mock data and fallbacks for Lineage and Data Quality (proposals 0019, 0020)

export interface QualityExpect {
  column: string;
  op: string;
  value: string | number;
}

export interface QualityLatestResult {
  run_key: string;
  passed: boolean;
  value: string;
  at_ms: number;
}

export interface QualityCheckItem {
  pipeline_id: string;
  pipeline_name: string;
  step_id: string;
  sql: string;
  expect: QualityExpect;
  on_fail: "fail" | "warn" | string;
  latest: QualityLatestResult | null;
}

export interface QualityHistoryItem {
  pipeline_id: string;
  pipeline_name: string;
  step_id: string;
  run_key: string;
  passed: boolean;
  value: string;
  at_ms: number;
}

export interface TableQualityResponse {
  table_id: string;
  checks: QualityCheckItem[];
  history: QualityHistoryItem[];
}

export interface LineageVia {
  kind: "pipeline" | "run" | "job" | "sql" | string;
  id: string;
  name: string;
  who?: string;
}

export interface LineageNode {
  id: string;
  kind: "table" | "view" | "volume" | "model" | "feature_view" | "endpoint" | string;
  name: string;
  path: string;
}

export interface LineageEdge {
  src: string;
  dst: string;
  via: LineageVia;
  last_ms: number;
  count: number;
}

export interface LineageGraph {
  nodes: LineageNode[];
  edges: LineageEdge[];
}

export function isMockEnabled(): boolean {
  if (typeof window === "undefined") return false;
  try {
    return new URLSearchParams(window.location.search).get("mock") === "1";
  } catch {
    return false;
  }
}

/**
 * Generates mock table quality checks and history for a given table id.
 */
export function getMockTableQuality(tableId: string): TableQualityResponse {
  const now = Date.now();
  const HOUR = 3600 * 1000;
  const DAY = 24 * HOUR;

  const checks: QualityCheckItem[] = [
    {
      pipeline_id: "pipe-daily-orders-001",
      pipeline_name: "daily_orders_pipeline",
      step_id: "check_no_null_keys",
      sql: "SELECT count(*) AS bad FROM nyc.main.trips WHERE vendor_id IS NULL",
      expect: { column: "bad", op: "==", value: 0 },
      on_fail: "fail",
      latest: {
        run_key: "run-20261115-020000",
        passed: true,
        value: "0",
        at_ms: now - 45 * 60 * 1000,
      },
    },
    {
      pipeline_id: "pipe-daily-orders-001",
      pipeline_name: "daily_orders_pipeline",
      step_id: "check_positive_duration",
      sql: "SELECT count(*) AS bad FROM nyc.main.trips WHERE trip_duration_seconds < 0",
      expect: { column: "bad", op: "==", value: 0 },
      on_fail: "fail",
      latest: {
        run_key: "run-20261115-020000",
        passed: true,
        value: "0",
        at_ms: now - 45 * 60 * 1000,
      },
    },
    {
      pipeline_id: "pipe-daily-orders-001",
      pipeline_name: "daily_orders_pipeline",
      step_id: "check_fare_outliers",
      sql: "SELECT count(*) AS bad FROM nyc.main.trips WHERE fare_amount > 500",
      expect: { column: "bad", op: "==", value: 0 },
      on_fail: "warn",
      latest: {
        run_key: "run-20261115-020000",
        passed: false,
        value: "3",
        at_ms: now - 45 * 60 * 1000,
      },
    },
    {
      pipeline_id: "pipe-weekly-audit-002",
      pipeline_name: "weekly_quality_audit",
      step_id: "check_minimum_row_count",
      sql: "SELECT count(*) AS total FROM nyc.main.trips",
      expect: { column: "total", op: ">=", value: 1000 },
      on_fail: "fail",
      latest: {
        run_key: "run-20261114-060000",
        passed: true,
        value: "2840",
        at_ms: now - 28 * HOUR,
      },
    },
  ];

  const history: QualityHistoryItem[] = [];

  // Populate synthetic run history for trend visualization (past 10 runs for each check)
  for (const c of checks) {
    const isOutlierCheck = c.step_id === "check_fare_outliers";
    for (let i = 0; i < 10; i++) {
      const at = now - (i * 24 * HOUR + 45 * 60 * 1000);
      let passed = true;
      let val = "0";

      if (c.step_id === "check_minimum_row_count") {
        val = String(2800 - i * 15 + Math.floor(Math.sin(i) * 50));
        passed = Number(val) >= 1000;
      } else if (isOutlierCheck) {
        // Occasionally has 1 to 4 outliers
        const count = i === 0 || i === 4 || i === 7 ? (i === 0 ? 3 : 1) : 0;
        passed = count === 0;
        val = String(count);
      }

      history.push({
        pipeline_id: c.pipeline_id,
        pipeline_name: c.pipeline_name,
        step_id: c.step_id,
        run_key: `run-key-${i}`,
        passed,
        value: val,
        at_ms: at,
      });
    }
  }

  // Sort history descending by at_ms
  history.sort((a, b) => b.at_ms - a.at_ms);

  return {
    table_id: tableId,
    checks,
    history,
  };
}

/**
 * Returns mock lineage nodes and edges for any securable, respecting depth (1 to 3) and direction ("up" | "down" | "both").
 */
export function getMockLineage(
  targetId: string,
  params?: { direction?: "up" | "down" | "both"; depth?: number },
): LineageGraph {
  const depth = Math.min(Math.max(params?.depth ?? 2, 1), 3);
  const direction = params?.direction ?? "both";
  const now = Date.now();
  const HOUR = 3600 * 1000;
  const DAY = 24 * HOUR;

  // The center node (the target securable being inspected)
  const centerNode: LineageNode = {
    id: targetId,
    kind: "table",
    name: "trips",
    path: "nyc.main.trips",
  };

  // Upstream graph:
  // Layer -1 (immediate sources):
  const rawVolume: LineageNode = {
    id: "vol-raw-trips-01",
    kind: "volume",
    name: "raw_trips_csv",
    path: "nyc.landing.raw_trips_csv",
  };
  const stgTable: LineageNode = {
    id: "tbl-stg-trips-02",
    kind: "table",
    name: "stg_trips",
    path: "nyc.staging.stg_trips",
  };

  // Layer -2 (sources of layer -1):
  const extS3Volume: LineageNode = {
    id: "vol-ext-s3-03",
    kind: "volume",
    name: "s3_telemetry_landing",
    path: "external.s3.telemetry_landing",
  };

  // Downstream graph:
  // Layer +1 (immediate consumers):
  const dailySummary: LineageNode = {
    id: "tbl-daily-summary-04",
    kind: "table",
    name: "daily_summary",
    path: "nyc.analytics.daily_summary",
  };
  const activeTripsView: LineageNode = {
    id: "view-active-trips-05",
    kind: "view",
    name: "active_trips_view",
    path: "nyc.main.active_trips_view",
  };
  const tripFeatures: LineageNode = {
    id: "fv-trip-features-06",
    kind: "feature_view",
    name: "trip_features",
    path: "features.trips.trip_features",
  };

  // Layer +2 (consumers of layer +1):
  const monthlyMetrics: LineageNode = {
    id: "tbl-monthly-metrics-07",
    kind: "table",
    name: "monthly_metrics",
    path: "nyc.reporting.monthly_metrics",
  };
  const farePredictorModel: LineageNode = {
    id: "mdl-fare-predictor-08",
    kind: "model",
    name: "fare_predictor_v2",
    path: "ml.models.fare_predictor_v2",
  };

  // Layer +3 (consumers of layer +2):
  const fareServingEndpoint: LineageNode = {
    id: "ep-fare-serving-09",
    kind: "endpoint",
    name: "fare_realtime_serving",
    path: "serving.endpoints.fare_realtime_serving",
  };

  // Define edges with metadata (via: pipeline or run with name, when, who)
  const allEdges: (LineageEdge & { upstreamLayer?: number; downstreamLayer?: number })[] = [
    // Upstream layer -2 -> -1
    {
      src: extS3Volume.id,
      dst: rawVolume.id,
      via: {
        kind: "job",
        id: "job-sync-s3-telemetry",
        name: "s3_sync_telemetry_job",
        who: "ana",
      },
      last_ms: now - 3 * DAY,
      count: 14,
      upstreamLayer: 2,
    },
    // Upstream layer -1 -> Center
    {
      src: rawVolume.id,
      dst: targetId,
      via: {
        kind: "pipeline",
        id: "pipe-raw-import-001",
        name: "raw_import_pipeline",
        who: "ana",
      },
      last_ms: now - 4 * HOUR,
      count: 42,
      upstreamLayer: 1,
    },
    {
      src: stgTable.id,
      dst: targetId,
      via: {
        kind: "pipeline",
        id: "pipe-enrich-trips-002",
        name: "enrich_trips_pipeline",
        who: "bob",
      },
      last_ms: now - 6 * HOUR,
      count: 28,
      upstreamLayer: 1,
    },
    // Center -> Downstream layer +1
    {
      src: targetId,
      dst: dailySummary.id,
      via: {
        kind: "pipeline",
        id: "pipe-daily-aggregates-003",
        name: "daily_aggregates_pipeline",
        who: "ana",
      },
      last_ms: now - 2 * HOUR,
      count: 65,
      downstreamLayer: 1,
    },
    {
      src: targetId,
      dst: activeTripsView.id,
      via: {
        kind: "sql",
        id: "view-def-active-trips",
        name: "active_trips_view_def",
        who: "ana",
      },
      last_ms: now - 2 * DAY,
      count: 1,
      downstreamLayer: 1,
    },
    {
      src: targetId,
      dst: tripFeatures.id,
      via: {
        kind: "pipeline",
        id: "pipe-extract-features-004",
        name: "extract_features_pipeline",
        who: "ana",
      },
      last_ms: now - 5 * HOUR,
      count: 19,
      downstreamLayer: 1,
    },
    // Downstream layer +1 -> Downstream layer +2
    {
      src: dailySummary.id,
      dst: monthlyMetrics.id,
      via: {
        kind: "pipeline",
        id: "pipe-monthly-rollup-005",
        name: "monthly_rollup_job",
        who: "bob",
      },
      last_ms: now - 1 * DAY,
      count: 8,
      downstreamLayer: 2,
    },
    {
      src: tripFeatures.id,
      dst: farePredictorModel.id,
      via: {
        kind: "pipeline",
        id: "pipe-train-fare-model-006",
        name: "train_fare_model_pipeline",
        who: "ana",
      },
      last_ms: now - 3 * DAY,
      count: 4,
      downstreamLayer: 2,
    },
    // Downstream layer +2 -> Downstream layer +3
    {
      src: farePredictorModel.id,
      dst: fareServingEndpoint.id,
      via: {
        kind: "pipeline",
        id: "pipe-deploy-serving-007",
        name: "deploy_serving_pipeline",
        who: "ana",
      },
      last_ms: now - 5 * DAY,
      count: 2,
      downstreamLayer: 3,
    },
  ];

  const nodeMap = new Map<string, LineageNode>();
  nodeMap.set(centerNode.id, centerNode);

  const selectedEdges: LineageEdge[] = [];

  for (const edge of allEdges) {
    const isUpstream = edge.upstreamLayer !== undefined;
    const isDownstream = edge.downstreamLayer !== undefined;

    if (isUpstream && (direction === "up" || direction === "both")) {
      if ((edge.upstreamLayer ?? 0) <= depth) {
        selectedEdges.push({
          src: edge.src,
          dst: edge.dst,
          via: edge.via,
          last_ms: edge.last_ms,
          count: edge.count,
        });
        if (edge.upstreamLayer === 1) {
          if (edge.src === rawVolume.id) nodeMap.set(rawVolume.id, rawVolume);
          if (edge.src === stgTable.id) nodeMap.set(stgTable.id, stgTable);
        } else if (edge.upstreamLayer === 2) {
          if (edge.src === extS3Volume.id) nodeMap.set(extS3Volume.id, extS3Volume);
          if (edge.dst === rawVolume.id) nodeMap.set(rawVolume.id, rawVolume);
        }
      }
    }

    if (isDownstream && (direction === "down" || direction === "both")) {
      if ((edge.downstreamLayer ?? 0) <= depth) {
        selectedEdges.push({
          src: edge.src,
          dst: edge.dst,
          via: edge.via,
          last_ms: edge.last_ms,
          count: edge.count,
        });
        if (edge.downstreamLayer === 1) {
          if (edge.dst === dailySummary.id) nodeMap.set(dailySummary.id, dailySummary);
          if (edge.dst === activeTripsView.id) nodeMap.set(activeTripsView.id, activeTripsView);
          if (edge.dst === tripFeatures.id) nodeMap.set(tripFeatures.id, tripFeatures);
        } else if (edge.downstreamLayer === 2) {
          if (edge.src === dailySummary.id) nodeMap.set(dailySummary.id, dailySummary);
          if (edge.dst === monthlyMetrics.id) nodeMap.set(monthlyMetrics.id, monthlyMetrics);
          if (edge.src === tripFeatures.id) nodeMap.set(tripFeatures.id, tripFeatures);
          if (edge.dst === farePredictorModel.id) nodeMap.set(farePredictorModel.id, farePredictorModel);
        } else if (edge.downstreamLayer === 3) {
          if (edge.src === farePredictorModel.id) nodeMap.set(farePredictorModel.id, farePredictorModel);
          if (edge.dst === fareServingEndpoint.id) nodeMap.set(fareServingEndpoint.id, fareServingEndpoint);
        }
      }
    }
  }

  return {
    nodes: Array.from(nodeMap.values()),
    edges: selectedEdges,
  };
}
