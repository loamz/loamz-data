/**
 * Plain-English translator for cron expressions and intervals in Loamz Data.
 * By design, all scheduled execution in Loamz Data uses UTC.
 */

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] as const;
const DAY_ALIASES: Record<string, string> = {
  "0": "Sunday",
  "7": "Sunday",
  "1": "Monday",
  "2": "Tuesday",
  "3": "Wednesday",
  "4": "Thursday",
  "5": "Friday",
  "6": "Saturday",
  sun: "Sunday",
  mon: "Monday",
  tue: "Tuesday",
  wed: "Wednesday",
  thu: "Thursday",
  fri: "Friday",
  sat: "Saturday",
};

const pad = (n: number | string): string => String(n).padStart(2, "0");

/** Formats an interval given in seconds into plain English. */
export function intervalToEnglish(secondsStrOrNum: string | number): string {
  const sec = typeof secondsStrOrNum === "number" ? secondsStrOrNum : parseInt(secondsStrOrNum, 10);
  if (isNaN(sec) || sec <= 0) return "Custom interval";
  if (sec % 86400 === 0) {
    const days = sec / 86400;
    return days === 1 ? "Every day" : `Every ${days} days`;
  }
  if (sec % 3600 === 0) {
    const hours = sec / 3600;
    return hours === 1 ? "Every hour" : `Every ${hours} hours`;
  }
  if (sec % 60 === 0) {
    const minutes = sec / 60;
    return minutes === 1 ? "Every minute" : `Every ${minutes} minutes`;
  }
  return `Every ${sec} seconds`;
}

/**
 * Converts a 5-part UTC cron expression into plain English.
 * @param expr Standard 5-field cron expression or predefined alias (@daily, @hourly, etc.)
 * @param tz Timezone label to append when a specific time or hour is involved (default "UTC")
 */
export function cronToEnglish(expr: string, tz = "UTC"): string {
  const trimmed = expr.trim();
  if (!trimmed) return "No schedule";

  // Predefined aliases
  switch (trimmed.toLowerCase()) {
    case "@hourly":
      return "Every hour";
    case "@daily":
    case "@midnight":
      return `Every day at 00:00 ${tz}`;
    case "@weekly":
      return `Every week on Sunday at 00:00 ${tz}`;
    case "@monthly":
      return `Every month on day 1 at 00:00 ${tz}`;
    case "@yearly":
    case "@annually":
      return `Every year on January 1 at 00:00 ${tz}`;
  }

  let parts = trimmed.split(/\s+/);
  if (parts.length === 7) {
    // 7-part format: [sec, min, hour, dom, mon, dow, year]
    parts = parts.slice(1, 6);
  } else if (parts.length === 6) {
    // 6-part format: [sec, min, hour, dom, mon, dow]
    parts = parts.slice(1, 6);
  }

  if (parts.length !== 5) {
    return `Cron: ${trimmed} (${tz})`;
  }

  const [min, hour, dom, mon, dow] = parts;

  // 1. Every minute (* * * * * or */1 * * * *)
  if ((min === "*" || min === "*/1") && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
    return "Every minute";
  }

  // 2. Every N minutes (*/N * * * *)
  const stepMin = min.match(/^\*\/(\d+)$/);
  if (stepMin && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
    const n = parseInt(stepMin[1], 10);
    return n === 1 ? "Every minute" : `Every ${n} minutes`;
  }

  // 3. Hourly (0 * * * *)
  if (min === "0" && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
    return "Every hour";
  }
  if (/^\d+$/.test(min) && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
    return `Every hour at minute ${min}`;
  }

  // 4. Every N hours (0 */N * * * or M */N * * *)
  const stepHour = hour.match(/^\*\/(\d+)$/);
  if (stepHour && dom === "*" && mon === "*" && dow === "*") {
    const h = parseInt(stepHour[1], 10);
    const unit = h === 1 ? "hour" : `${h} hours`;
    if (min === "0") {
      return `Every ${unit} ${tz}`;
    }
    return `Every ${unit} at minute ${min} ${tz}`;
  }

  const isNumericMin = /^\d+$/.test(min);
  const isNumericHour = /^\d+$/.test(hour);

  if (isNumericMin && isNumericHour) {
    const time = `${pad(hour)}:${pad(min)} ${tz}`;

    // 5. Weekdays (e.g. 0 9 * * 1-5 or 0 9 * * MON-FRI)
    const dowLower = dow.toLowerCase();
    if (dom === "*" && mon === "*" && (dowLower === "1-5" || dowLower === "mon-fri")) {
      return `Every weekday at ${time}`;
    }

    // 6. Specific day of week (e.g. 0 0 * * 0, 0 9 * * 1)
    if (dom === "*" && mon === "*" && dow !== "*") {
      const dayName = DAY_ALIASES[dowLower];
      if (dayName) {
        return `Every week on ${dayName} at ${time}`;
      }
    }

    // 7. Monthly on specific day (e.g. 0 0 1 * *, 30 9 15 * *)
    if (/^\d+$/.test(dom) && mon === "*" && dow === "*") {
      return `Every month on day ${dom} at ${time}`;
    }

    // 8. Daily at HH:MM (e.g. 0 0 * * *, 30 9 * * *)
    if (dom === "*" && mon === "*" && dow === "*") {
      return `Every day at ${time}`;
    }
  }

  return `Cron: ${trimmed} (${tz})`;
}

/**
 * Human-readable trigger text for a schedule definition.
 */
export function cadenceToEnglish(kind: "cron" | "interval", cadence: string, tz = "UTC"): string {
  if (kind === "interval") {
    return intervalToEnglish(cadence);
  }
  return cronToEnglish(cadence, tz);
}

/**
 * Returns trigger status text: e.g. "Scheduled" or "Paused - Scheduled", along with plain English cadence.
 */
export function triggerDescription(schedule: { state: string; cadence_kind: "cron" | "interval"; cadence: string }): {
  status: string;
  cadenceText: string;
  full: string;
} {
  const isPaused = schedule.state === "paused";
  const status = isPaused ? "Paused - Scheduled" : "Scheduled";
  const cadenceText = cadenceToEnglish(schedule.cadence_kind, schedule.cadence);
  return {
    status,
    cadenceText,
    full: `${status} (${cadenceText})`,
  };
}
