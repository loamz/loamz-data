import { describe, expect, it } from "vitest";
import type { Run, Schedule } from "./api";
import { filterRuns, filterSchedules, summarizeLast24h } from "./jobRuns";

const NOW = 1_700_000_000_000;
const HOUR = 3_600_000;

function makeSchedule(overrides: Partial<Schedule>): Schedule {
  return {
    id: "sched-1",
    name: "daily_etl",
    state: "active",
    cadence_kind: "cron",
    cadence: "0 2 * * *",
    next_run_ms: NOW + HOUR,
    alerts_enabled: false,
    last_error: "",
    owner: "ana",
    created_ms: NOW - 10 * HOUR,
    ...overrides,
  };
}

function makeRun(overrides: Partial<Run>): Run {
  return {
    id: "run-1",
    kind: "job",
    state: "succeeded",
    title: "clean.py",
    requested_by: "ana",
    on_behalf_of: "ana",
    target_id: "t-1",
    created_ms: NOW - HOUR,
    started_ms: NOW - HOUR + 1000,
    finished_ms: NOW - HOUR + 5000,
    error: "",
    exit_code: 0,
    cancelling: false,
    queued_ms: 1000,
    run_ms: 4000,
    ...overrides,
  };
}

describe("filterSchedules", () => {
  const schedules = [
    makeSchedule({ id: "s1", name: "alpha_job", state: "active", owner: "ana" }),
    makeSchedule({ id: "s2", name: "beta_job", state: "paused", owner: "user:ana" }),
    makeSchedule({ id: "s3", name: "gamma_job", state: "active", owner: "bob" }),
  ];

  it("filters by All, Mine, Scheduled, and name", () => {
    expect(filterSchedules(schedules, { tab: "all", name: "", mySubject: "ana" }).map((s) => s.id)).toEqual(["s1", "s2", "s3"]);
    expect(filterSchedules(schedules, { tab: "mine", name: "", mySubject: "ana" }).map((s) => s.id)).toEqual(["s1", "s2"]);
    expect(filterSchedules(schedules, { tab: "scheduled", name: "", mySubject: "ana" }).map((s) => s.id)).toEqual(["s1", "s3"]);
    expect(filterSchedules(schedules, { tab: "all", name: "BETA", mySubject: "ana" }).map((s) => s.id)).toEqual(["s2"]);
  });
});

describe("filterRuns", () => {
  const runs = [
    makeRun({ id: "r1", state: "succeeded", requested_by: "ana", schedule_id: "s1", created_ms: NOW - 2 * HOUR }),
    makeRun({ id: "r2", state: "failed", requested_by: "bob", schedule_id: null, title: "broken.py", created_ms: NOW - 48 * HOUR }),
    makeRun({ id: "r3", state: "running", requested_by: "ana", schedule_id: "s2", created_ms: NOW - 10 * 24 * HOUR }),
  ];

  it("filters by state, person, job, time, and text", () => {
    expect(filterRuns(runs, { state: "failed", nowMs: NOW }).map((r) => r.id)).toEqual(["r2"]);
    expect(filterRuns(runs, { person: "ana", nowMs: NOW }).map((r) => r.id)).toEqual(["r1", "r3"]);
    expect(filterRuns(runs, { job: "adhoc", nowMs: NOW }).map((r) => r.id)).toEqual(["r2"]);
    expect(filterRuns(runs, { job: "s1", nowMs: NOW }).map((r) => r.id)).toEqual(["r1"]);
    expect(filterRuns(runs, { time: "24h", nowMs: NOW }).map((r) => r.id)).toEqual(["r1"]);
    expect(filterRuns(runs, { time: "7d", nowMs: NOW }).map((r) => r.id)).toEqual(["r1", "r2"]);
    expect(filterRuns(runs, { text: "broken", nowMs: NOW }).map((r) => r.id)).toEqual(["r2"]);
  });
});

describe("summarizeLast24h", () => {
  it("counts succeeded, failed, running, and cancelled runs in the last 24 hours", () => {
    const runs = [
      makeRun({ id: "1", state: "succeeded", created_ms: NOW - 1 * HOUR }),
      makeRun({ id: "2", state: "failed", created_ms: NOW - 2 * HOUR }),
      makeRun({ id: "3", state: "timed_out", created_ms: NOW - 3 * HOUR }),
      makeRun({ id: "4", state: "running", created_ms: NOW - 4 * HOUR }),
      makeRun({ id: "5", state: "queued", created_ms: NOW - 5 * HOUR }),
      makeRun({ id: "6", state: "cancelled", created_ms: NOW - 6 * HOUR }),
      makeRun({ id: "7", state: "succeeded", created_ms: NOW - 30 * HOUR }),
    ];
    expect(summarizeLast24h(runs, NOW)).toEqual({
      total: 6,
      succeeded: 1,
      failed: 2,
      running: 2,
      cancelled: 1,
    });
  });
});
