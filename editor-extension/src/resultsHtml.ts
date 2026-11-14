// The page of the Results panel. Values arrive as data in messages and are shown with textContent, never as HTML. Pure.

export function resultsHtml(nonce: string, cspSource: string): string {
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${cspSource} 'nonce-${nonce}'; script-src 'nonce-${nonce}';">
<meta name="viewport" content="width=device-width, initial-scale=1">
<style nonce="${nonce}">
  body { font: var(--vscode-font-size) var(--vscode-font-family); color: var(--vscode-foreground); padding: 0; margin: 0; }
  #bar { display: flex; gap: 8px; align-items: center; padding: 6px 10px; position: sticky; top: 0; background: var(--vscode-editor-background); border-bottom: 1px solid var(--vscode-panel-border); }
  #title { font-weight: 600; flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  #meta { opacity: .7; white-space: nowrap; }
  button { background: var(--vscode-button-secondaryBackground); color: var(--vscode-button-secondaryForeground); border: 0; padding: 3px 10px; cursor: pointer; border-radius: 2px; }
  button:hover { background: var(--vscode-button-secondaryHoverBackground); }
  table { border-collapse: collapse; width: max-content; min-width: 100%; }
  th { text-align: left; position: sticky; top: 33px; background: var(--vscode-editor-background); border-bottom: 1px solid var(--vscode-panel-border); padding: 3px 12px; cursor: pointer; user-select: none; white-space: nowrap; }
  th small { opacity: .6; font-weight: normal; margin-left: 4px; }
  td { padding: 2px 12px; font-family: var(--vscode-editor-font-family); white-space: nowrap; max-width: 480px; overflow: hidden; text-overflow: ellipsis; }
  td.num { text-align: right; } td.null { opacity: .5; font-style: italic; }
  tr:nth-child(even) td { background: color-mix(in srgb, var(--vscode-foreground) 4%, transparent); }
  #error { color: var(--vscode-errorForeground); padding: 10px 12px; white-space: pre-wrap; font-family: var(--vscode-editor-font-family); }
  #empty { opacity: .7; padding: 14px 12px; }
</style></head>
<body>
<div id="bar"><span id="title">Results</span><span id="meta"></span><button id="copy" hidden>Copy</button><button id="csv" hidden>Export CSV</button></div>
<div id="error" hidden></div>
<div id="empty">Run a SQL statement to see its rows here.</div>
<div id="grid"></div>
<script nonce="${nonce}">
(function () {
  const vscode = acquireVsCodeApi();
  const $ = (id) => document.getElementById(id);
  let data = null, order = [], sortCol = -1, sortDir = 1;
  const MAX_ROWS = 2000;

  function cmp(a, b) {
    if (a === null || a === undefined) return b === null || b === undefined ? 0 : 1;
    if (b === null || b === undefined) return -1;
    if (typeof a === 'number' && typeof b === 'number') return a - b;
    return String(typeof a === 'object' ? JSON.stringify(a) : a).localeCompare(String(typeof b === 'object' ? JSON.stringify(b) : b), undefined, { numeric: true });
  }
  function resort() {
    order = data.rows.map((_, i) => i);
    if (sortCol >= 0) {
      order.sort((x, y) => {
        const a = data.rows[x][sortCol], b = data.rows[y][sortCol];
        const nullA = a === null || a === undefined, nullB = b === null || b === undefined;
        if (nullA || nullB) return cmp(a, b);
        return cmp(a, b) * sortDir;
      });
    }
  }
  function render() {
    const grid = $('grid');
    grid.textContent = '';
    if (!data || !data.result) { return; }
    const t = document.createElement('table');
    const thead = t.createTHead().insertRow();
    data.result.columns.forEach((c, i) => {
      const th = document.createElement('th');
      th.textContent = c.name + (sortCol === i ? (sortDir > 0 ? ' \\u25B2' : ' \\u25BC') : '');
      const small = document.createElement('small'); small.textContent = c.type; th.appendChild(small);
      th.addEventListener('click', () => { sortDir = sortCol === i ? -sortDir : 1; sortCol = i; resort(); render(); });
      thead.appendChild(th);
    });
    const body = t.createTBody();
    order.slice(0, MAX_ROWS).forEach((ri) => {
      const tr = body.insertRow();
      data.result.rows[ri].forEach((v) => {
        const td = tr.insertCell();
        if (v === null || v === undefined) { td.textContent = 'null'; td.className = 'null'; }
        else { td.textContent = typeof v === 'object' ? JSON.stringify(v) : String(v); if (typeof v === 'number') td.className = 'num'; }
      });
    });
    grid.appendChild(t);
  }
  window.addEventListener('message', (e) => {
    const m = e.data;
    if (m.type !== 'result') return;
    data = m.shown;
    $('title').textContent = data.title || 'Results';
    $('meta').textContent = data.meta || '';
    $('empty').hidden = true;
    const has = !!data.result;
    $('error').hidden = !data.error; $('error').textContent = data.error || '';
    $('copy').hidden = !has; $('csv').hidden = !has;
    sortCol = -1; sortDir = 1;
    if (has) { data.rows = data.result.rows; resort(); }
    render();
  });
  $('copy').addEventListener('click', () => vscode.postMessage({ type: 'copy', order }));
  $('csv').addEventListener('click', () => vscode.postMessage({ type: 'export', order }));
  vscode.postMessage({ type: 'ready' });
})();
</script></body></html>`;
}
