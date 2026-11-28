import { commands, menus } from "@apache-superset/core";

// SQL Lab's compute picker, in the query's toolbar (where Databricks has its warehouse). Compute is not part of the catalog: any compute reads any catalog it
// may, so it is its own choice. The Data server answers on Superset's own address (its door) with the workspace's compute and this person's choice;
// every SQL Lab query and chart of theirs runs on it, and with none chosen the workspace picks.
const PLACE = "/superset-ui/loamz/compute";
const COMMAND = "loamz.compute-picker.choose";
const TITLE = "Compute";

interface Compute {
  id: string;
  name: string;
  kind: string;
  up: boolean;
}
interface Choice {
  items: Compute[];
  chosen: string | null;
}

let choice: Choice | null = null;
let registered: { dispose(): void } | null = null;
let open: HTMLElement | null = null;

const nameOf = (c: Choice | null) => (c?.chosen ? c.items.find((i) => i.id === c.chosen)?.name : null) ?? "Any (the workspace picks)";

function register() {
  registered?.dispose();
  registered = commands.registerCommand(
    { id: COMMAND, title: TITLE, icon: "DesktopOutlined", description: `Compute: ${nameOf(choice)}` },
    () => void toggle(),
  );
}

async function load(): Promise<Choice> {
  const r = await fetch(PLACE, { credentials: "same-origin" });
  if (!r.ok) throw new Error(`could not load the compute (${r.status})`);
  choice = (await r.json()) as Choice;
  register();
  return choice;
}

async function choose(id: string | null) {
  const r = await fetch(PLACE, {
    method: "PUT",
    credentials: "same-origin",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ compute: id }),
  });
  if (!r.ok) throw new Error(`not saved (${r.status})`);
  if (choice) choice = { ...choice, chosen: id };
  register();
}

/** The colours of the panel the button sits on, so the list follows Superset's light or dark: the first ancestor with a solid background. */
function colours(from: Element): { bg: string; fg: string } {
  const solid = (c: string) => {
    const parts = c.match(/[\d.]+/g);
    return parts !== null && (parts.length < 4 || Number(parts[3]) >= 1);
  };
  let el: Element | null = from;
  while (el) {
    const bg = getComputedStyle(el).backgroundColor;
    if (bg && bg !== "transparent" && solid(bg)) return { bg, fg: getComputedStyle(el).color };
    el = el.parentElement;
  }
  const body = getComputedStyle(document.body);
  return { bg: body.backgroundColor || "#fff", fg: body.color || "#000" };
}

function close() {
  open?.remove();
  open = null;
  document.removeEventListener("mousedown", outside, true);
}

function outside(e: MouseEvent) {
  if (open && !open.contains(e.target as Node)) close();
}

async function toggle() {
  if (open) return close();
  const button = document.querySelector<HTMLElement>(`button[aria-label="${TITLE}"]`);
  const at = button?.getBoundingClientRect() ?? { left: 16, bottom: 120 };
  const { bg, fg } = colours(button ?? document.body);
  const list = document.createElement("div");
  list.setAttribute("role", "menu");
  list.setAttribute("aria-label", "Choose compute");
  Object.assign(list.style, {
    position: "fixed",
    left: `${Math.max(8, Math.min(at.left, window.innerWidth - 240))}px`,
    top: `${at.bottom + 4}px`,
    zIndex: "1050",
    minWidth: "260px",
    padding: "4px",
    borderRadius: "6px",
    background: bg,
    color: fg,
    boxShadow: "0 6px 16px rgba(0,0,0,.18), 0 0 0 1px rgba(127,127,127,.25)",
    font: "inherit",
    fontSize: "13px",
  });
  open = list;
  document.body.appendChild(list);
  document.addEventListener("mousedown", outside, true);
  const note = (text: string) => {
    const p = document.createElement("div");
    p.textContent = text;
    Object.assign(p.style, { padding: "6px 10px", opacity: "0.7" });
    list.appendChild(p);
  };
  try {
    const now = await load();
    const options: Array<{ id: string | null; name: string; detail: string }> = [
      { id: null, name: "Any", detail: "The workspace picks one that is running" },
      ...now.items.map((c) => ({
        id: c.id,
        name: c.name,
        detail: `${c.kind === "serverless" ? "Serverless" : "Machine"} · ${c.up ? "running" : "stopped"}`,
      })),
    ];
    for (const o of options) {
      const item = document.createElement("button");
      item.type = "button";
      item.setAttribute("role", "menuitemradio");
      item.setAttribute("aria-checked", String(now.chosen === o.id));
      Object.assign(item.style, {
        display: "grid",
        gridTemplateColumns: "16px 1fr",
        alignItems: "start",
        columnGap: "6px",
        width: "100%",
        textAlign: "left",
        padding: "6px 10px",
        border: "0",
        borderRadius: "4px",
        background: "transparent",
        color: "inherit",
        font: "inherit",
        cursor: "pointer",
      });
      const tick = document.createElement("span");
      tick.textContent = now.chosen === o.id ? "✓" : "";
      const text = document.createElement("span");
      const name = document.createElement("span");
      name.textContent = o.name;
      Object.assign(name.style, { display: "block", fontWeight: "600" });
      const detail = document.createElement("span");
      detail.textContent = o.detail;
      Object.assign(detail.style, { display: "block", fontSize: "12px", opacity: "0.7" });
      text.append(name, detail);
      item.append(tick, text);
      item.onmouseenter = () => (item.style.background = "rgba(127,127,127,.15)");
      item.onmouseleave = () => (item.style.background = "transparent");
      item.onclick = () => {
        choose(o.id).then(close, (e: Error) => note(e.message));
      };
      list.appendChild(item);
    }
    const rule = document.createElement("div");
    Object.assign(rule.style, { height: "1px", margin: "4px 0", background: "rgba(127,127,127,.25)" });
    list.appendChild(rule);
    // The console's Compute page (start, stop, attach), on the workspace's own site: Superset is framed by it, on a sibling address.
    const manage = document.createElement("a");
    manage.textContent = "Manage compute…";
    manage.href = `${location.protocol}//w-${location.host.slice(2)}/compute`;
    manage.target = "_top";
    Object.assign(manage.style, { display: "block", padding: "6px 10px 6px 32px", color: "inherit", textDecoration: "none" });
    list.appendChild(manage);
  } catch (e) {
    note((e as Error).message);
  }
}

register();
menus.registerMenuItem({ view: "builtin.editor", command: COMMAND }, "sqllab.editor", "primary");
void load().catch(() => undefined);
