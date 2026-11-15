import type { Agent, AgentRun, AgentTrigger } from "@/agents";
import type { FunctionTool } from "@/api";

export const agents: Agent[] = [{ id: "example", name: "Data assistant", role: "Answers questions about your data", workspace_id: "mock", allowed_tools: ["sales.main.totals"], last_active: null, thread_id: "example-thread" }];
export const triggers: AgentTrigger[] = [{ name: "Daily summary", target_name: "Data assistant", kind: "cron", schedule: "0 9 * * *" }];
export const runs: AgentRun[] = [{ run_id: "example-run", status: "succeeded", duration_ms: 1200, started_at: null }];
export const tools: FunctionTool[] = [{ name: "sales.main.totals", description: "Calculate sales totals", input_schema: { type: "object", properties: {} } }];
