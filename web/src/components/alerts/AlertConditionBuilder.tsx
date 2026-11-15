import React from "react";
import { Input, Select } from "@/design";
import type { AlertCondition, AlertOperator } from "@/api";
import { formatCondition } from "./AlertBits";

const OPERATORS: { value: AlertOperator; label: string }[] = [
  { value: ">", label: "Greater than (>)" },
  { value: ">=", label: "Greater than or equal (>=)" },
  { value: "<", label: "Less than (<)" },
  { value: "<=", label: "Less than or equal (<=)" },
  { value: "==", label: "Equals (==)" },
  { value: "!=", label: "Does not equal (!=)" },
  { value: "rows_exist", label: "Query returns rows" },
  { value: "no_rows", label: "Query returns no rows" },
];

export function AlertConditionBuilder({
  condition,
  onChange,
  availableColumns = [],
}: {
  condition: AlertCondition;
  onChange: (c: AlertCondition) => void;
  availableColumns?: string[];
}) {
  const isRowCheck = condition.op === "rows_exist" || condition.op === "no_rows";

  return (
    <div className="space-y-3 rounded-lg border border-border bg-card p-3">
      <div className="flex flex-col gap-1">
        <span className="text-xs font-medium text-foreground">Trigger condition</span>
        <span className="text-2xs text-muted">
          The alert triggers when this condition evaluates to true on the first row of query results.
        </span>
      </div>

      <div className="grid gap-3 sm:grid-cols-3">
        <label className="block space-y-1.5">
          <span className="text-xs font-medium text-foreground">Condition type</span>
          <Select
            aria-label="Condition operator"
            value={condition.op}
            onValueChange={(op) => onChange({ ...condition, op: op as AlertOperator })}
            options={OPERATORS}
          />
        </label>

        {!isRowCheck && (
          <>
            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">
                Column <span className="font-normal text-muted">(or first column)</span>
              </span>
              {availableColumns.length > 0 ? (
                <Select
                  aria-label="Result column"
                  value={condition.column ?? ""}
                  onValueChange={(col) => onChange({ ...condition, column: col })}
                  options={[
                    { value: "", label: "(First column)" },
                    ...availableColumns.map((c) => ({ value: c, label: c })),
                  ]}
                />
              ) : (
                <Input
                  value={condition.column ?? ""}
                  onChange={(e) => onChange({ ...condition, column: e.target.value })}
                  placeholder="e.g. error_count"
                />
              )}
            </label>

            <label className="block space-y-1.5">
              <span className="text-xs font-medium text-foreground">Threshold value</span>
              <Input
                value={condition.value !== undefined ? String(condition.value) : ""}
                onChange={(e) => {
                  const val = e.target.value;
                  const num = Number(val);
                  onChange({
                    ...condition,
                    value: val === "" ? "" : !isNaN(num) ? num : val,
                  });
                }}
                placeholder="e.g. 100"
              />
            </label>
          </>
        )}
      </div>

      <div className="rounded border border-border/60 bg-background/50 px-3 py-2 text-xs text-muted">
        <span className="font-medium text-foreground">Condition summary: </span>
        <span>{formatCondition(condition)}</span>
      </div>
    </div>
  );
}
