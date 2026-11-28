import React, { useEffect, useState } from "react";
import { Input, Select } from "@/design";
import { cronToEnglish, intervalToEnglish } from "@/cron";

interface CadencePreset {
  id: string;
  kind: "cron" | "interval";
  cadence: string;
  label: string;
}

const PRESETS: CadencePreset[] = [
  { id: "15min", kind: "cron", cadence: "*/15 * * * *", label: "Every 15 minutes" },
  { id: "hourly", kind: "cron", cadence: "0 * * * *", label: "Hourly (0 * * * *)" },
  { id: "daily", kind: "cron", cadence: "0 0 * * *", label: "Daily at midnight UTC (0 0 * * *)" },
  { id: "weekdays", kind: "cron", cadence: "0 9 * * 1-5", label: "Every weekday at 09:00 UTC" },
  { id: "interval-hour", kind: "interval", cadence: "3600", label: "Every hour (interval: 3600s)" },
  { id: "custom-cron", kind: "cron", cadence: "", label: "Custom cron expression" },
  { id: "custom-interval", kind: "interval", cadence: "", label: "Custom interval (seconds)" },
];

export function AlertCadencePicker({
  cadenceKind,
  cadence,
  onChange,
}: {
  cadenceKind: "cron" | "interval";
  cadence: string;
  onChange: (kind: "cron" | "interval", cadence: string) => void;
}) {
  const match = PRESETS.find((p) => p.kind === cadenceKind && p.cadence === cadence);
  const [selectedType, setSelectedType] = useState<string>(
    match ? match.id : cadenceKind === "interval" ? "custom-interval" : "custom-cron"
  );
  const [customValue, setCustomValue] = useState<string>(match ? "" : cadence);

  useEffect(() => {
    const m = PRESETS.find((p) => p.kind === cadenceKind && p.cadence === cadence);
    setSelectedType(m ? m.id : cadenceKind === "interval" ? "custom-interval" : "custom-cron");
    if (!m) setCustomValue(cadence);
  }, [cadenceKind, cadence]);

  const handleTypeChange = (typeId: string) => {
    setSelectedType(typeId);
    const preset = PRESETS.find((p) => p.id === typeId);
    if (!preset) return;

    if (typeId === "custom-cron") {
      const val = customValue || "0 * * * *";
      onChange("cron", val);
    } else if (typeId === "custom-interval") {
      const val = customValue || "3600";
      onChange("interval", val);
    } else {
      onChange(preset.kind, preset.cadence);
    }
  };

  const handleCustomChange = (val: string) => {
    setCustomValue(val);
    const kind = selectedType === "custom-interval" ? "interval" : "cron";
    onChange(kind, val);
  };

  let explanation = "";
  if (cadenceKind === "interval") {
    try {
      explanation = intervalToEnglish(cadence);
    } catch {
      explanation = "Runs periodically";
    }
  } else {
    try {
      explanation = cronToEnglish(cadence);
    } catch {
      explanation = "Runs on schedule";
    }
  }

  return (
    <div className="space-y-3 rounded-lg border border-border bg-card p-3">
      <div className="flex flex-col gap-1">
        <span className="text-xs font-medium text-foreground">Schedule</span>
        <span className="text-2xs text-muted">How often the alert condition should be checked.</span>
      </div>

      <div className="grid gap-3 sm:grid-cols-2">
        <label className="block space-y-1.5">
          <span className="text-xs font-medium text-foreground">Frequency</span>
          <Select
            aria-label="Cadence frequency"
            value={selectedType}
            onValueChange={handleTypeChange}
            options={PRESETS.map((p) => ({ value: p.id, label: p.label }))}
          />
        </label>

        {(selectedType === "custom-cron" || selectedType === "custom-interval") && (
          <label className="block space-y-1.5">
            <span className="text-xs font-medium text-foreground">
              {selectedType === "custom-cron" ? "Cron expression" : "Interval (seconds)"}
            </span>
            <Input
              value={customValue || cadence}
              onChange={(e) => handleCustomChange(e.target.value)}
              placeholder={selectedType === "custom-cron" ? "0 * * * *" : "3600"}
              spellCheck={false}
            />
          </label>
        )}
      </div>

      <div className="rounded border border-border/60 bg-background/50 px-3 py-2 text-xs text-muted">
        <span className="font-medium text-foreground">Next runs: </span>
        <span>{explanation}</span>
      </div>
    </div>
  );
}
