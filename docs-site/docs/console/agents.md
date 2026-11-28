# Agents

The **Agents** page lets you create, configure, and chat with Loamz Agents scoped to the current workspace. Every action runs with your own signed-in identity and workspace permissions.

## Agents tab

- Lists the agents belonging to this workspace with their role, configured model (or **Default model**), and last active timestamp.
- **Create agent** opens a dialog to set the agent's **Name**, **Role**, **Instructions**, and optional **Model** (`provider/name`, or blank for the deployment default).
- **Edit** updates an existing agent's definition; **Delete** removes it after confirmation.

## Agent conversation

Open any agent from the list to view its definition and chat with it in its workspace conversation. Messages are sent through the Loamz Agents server (`POST /api/v1/threads` with `agent_id`, then `POST /api/v1/chat`). If the Agents server is offline or refuses a chat request (for example, when no model key is configured), the console shows the server's message directly.

## Tools tab

- **Data MCP server**: shows the workspace's streamable HTTP MCP endpoint (`/api/v1/workspaces/{ws}/mcp`) with a **Copy address** button.
- **Callable functions**: lists the catalog functions in this workspace that you have `EXECUTE` permission to call.

## Runs tab

Lists recent runs across this workspace's agents. Detailed execution traces will appear here in a later release.
