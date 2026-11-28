/**
 * Utilities for ingesting files and folders into Iceberg tables,
 * either on-demand or as automated recurring schedules.
 */

export type IngestSourceType = "volume" | "url" | "database";
export type IngestMode = "create" | "append" | "replace" | "merge";
export type IngestExecutionOption = "run_now" | "schedule";

export interface IngestConfig {
  sourceType: IngestSourceType;
  volume?: string;
  path?: string;
  folder?: string;
  url?: string;
  connection?: string;
  tables?: string[];
  query?: string;
  key?: string;
  target: string;
  mode?: IngestMode;
  format?: "csv" | "parquet";
  executionOption?: IngestExecutionOption;
  scheduleName?: string;
  cadence?: string;
  maxFiles?: number;
}

export interface IngestScheduleDefinition {
  volume: string;
  folder: string;
  format: "csv" | "parquet";
  target: string;
  max_files: number;
}

/**
 * Validates a target table identifier in `catalog.schema.table` format.
 * Returns the parsed catalog, schema, and table names, or null if invalid.
 */
export function parseTargetTable(target: string): { catalog: string; schema: string; table: string } | null {
  if (!target || typeof target !== "string") return null;
  const trimmed = target.trim();
  const parts = trimmed.split(".");
  if (parts.length !== 3) return null;
  const [catalog, schema, table] = parts.map((p) => p.trim());
  if (!catalog || !schema || !table) return null;
  // Valid identifiers: letters, digits, and underscores
  if (!/^[a-zA-Z0-9_]+$/.test(catalog) || !/^[a-zA-Z0-9_]+$/.test(schema) || !/^[a-zA-Z0-9_]+$/.test(table)) {
    return null;
  }
  return { catalog, schema, table };
}

/**
 * Infers whether a path or URL references CSV or Parquet by extension.
 * Defaults to "csv" when unrecognized or omitted.
 */
export function inferFormat(pathOrUrl: string): "csv" | "parquet" {
  if (!pathOrUrl || typeof pathOrUrl !== "string") return "csv";
  const clean = pathOrUrl.split("?")[0]?.split("#")[0]?.trim().toLowerCase() ?? "";
  if (clean.endsWith(".parquet")) {
    return "parquet";
  }
  return "csv";
}

/**
 * Validates an ingest request before execution or schedule creation.
 */
export function validateIngestRequest(req: IngestConfig): { valid: boolean; error?: string } {
  if (!req) {
    return { valid: false, error: "Ingest configuration is required." };
  }

  // 1. Target table validation
  if (!req.target || !req.target.trim()) {
    return { valid: false, error: "Target table is required." };
  }
  const parsedTarget = parseTargetTable(req.target);
  if (!parsedTarget) {
    return {
      valid: false,
      error: "Target table must be in catalog.schema.table format (letters, numbers, and underscores).",
    };
  }

  // 2. Mode validation
  if (req.mode && !["create", "append", "replace"].includes(req.mode)) {
    return { valid: false, error: "Mode must be 'create', 'append', or 'replace'." };
  }

  // 3. Source validation
  if (req.sourceType === "url") {
    if (req.executionOption === "schedule") {
      return { valid: false, error: "Scheduled ingest is only supported for volume folders." };
    }
    const url = req.url?.trim() ?? "";
    if (!url) {
      return { valid: false, error: "Source URL is required." };
    }
    if (!url.toLowerCase().startsWith("https://")) {
      return { valid: false, error: "Source URL must start with https://" };
    }
    try {
      const u = new URL(url);
      if (u.protocol !== "https:") {
        return { valid: false, error: "Source URL must start with https://" };
      }
      if (!u.hostname) {
        return { valid: false, error: "Source URL must include a host." };
      }
    } catch {
      return { valid: false, error: "Source URL is not a valid web address." };
    }
  } else if (req.sourceType === "volume") {
    if (!req.volume || !req.volume.trim()) {
      return { valid: false, error: "Volume is required." };
    }
    const pathOrFolder = (req.folder ?? req.path ?? "").trim();
    if (!pathOrFolder) {
      return { valid: false, error: "Folder or file path is required." };
    }
  } else if (req.sourceType === "database") {
    if (!req.connection || !req.connection.trim()) {
      return { valid: false, error: "Select a database connection." };
    }
    const hasTables = (req.tables?.length ?? 0) > 0;
    const hasQuery = Boolean(req.query && req.query.trim());
    if (!hasTables && !hasQuery) {
      return { valid: false, error: "Select at least one table or enter a SQL query." };
    }
    if (req.mode === "merge" && (!req.key || !req.key.trim())) {
      return { valid: false, error: "Merge mode requires a key column." };
    }
  } else {
    return { valid: false, error: "Source type must be 'volume', 'url', or 'database'." };
  }

  // 4. Schedule-specific validation
  if (req.executionOption === "schedule") {
    if (req.scheduleName !== undefined && !req.scheduleName.trim()) {
      return { valid: false, error: "Schedule name cannot be empty." };
    }
    if (req.cadence !== undefined && !req.cadence.trim()) {
      return { valid: false, error: "Cadence is required for scheduled ingest." };
    }
    if (req.maxFiles !== undefined && (req.maxFiles < 1 || req.maxFiles > 10)) {
      return { valid: false, error: "Max files must be between 1 and 10." };
    }
  }

  return { valid: true };
}

/**
 * Extracts folder, target, and format from a schedule definition if it represents an ingest job.
 * Returns null if the schedule is not an ingest definition.
 */
export function formatIngestSchedule(definition: any): { folder: string; target: string; format: string } | null {
  if (!definition || typeof definition !== "object") return null;

  const ing =
    definition.ingest && typeof definition.ingest === "object"
      ? definition.ingest
      : definition.kind === "ingest"
        ? definition
        : null;

  if (!ing) return null;

  const folder = ing.folder ?? ing.path ?? "";
  const target = ing.target ?? "";
  const format = ing.format ?? "csv";

  if (!target && !folder) return null;

  return {
    folder: String(folder),
    target: String(target),
    format: String(format),
  };
}

/**
 * Derives a clean default table name from a file path or URL.
 */
export function deriveDefaultTableName(filePathOrUrl: string): string {
  let target = filePathOrUrl;
  if (target.startsWith("http://") || target.startsWith("https://")) {
    try {
      target = new URL(target).pathname;
    } catch {
      target = target.split("?")[0]?.split("#")[0] ?? "";
    }
  }
  const filename = target.split("/").pop() ?? "";
  const base = filename.replace(/\.(csv|parquet)$/i, "").toLowerCase();
  const sanitized = base.replace(/[^a-z0-9_]/g, "_").replace(/^[^a-z]+/, "");
  return sanitized;
}
