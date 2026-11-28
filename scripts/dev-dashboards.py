#!/usr/bin/env python3
"""Create development dashboards through the real Superset door.

Without --system, seed the taxi dashboard and saved queries over nyc.main.trips.
With --system, create the workspace activity dashboard and query its datasets.
"""
import argparse
import json
import os
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("api", nargs="?", default="http://127.0.0.1:8020")
parser.add_argument("--workspace", default="Main")
parser.add_argument("--system", action="store_true")
args = parser.parse_args()
api = args.api.rstrip("/")
token = subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), "ana"], text=True).strip()


def call(method, path, body=None, headers=None):
    data = json.dumps(body).encode() if body is not None else None
    h = {"Content-Type": "application/json", **(headers or {})}
    req = urllib.request.Request(api + path, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=120) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw[:1] in (b"{", b"[") else raw)
    except urllib.error.HTTPError as e:
        return e.code, e.read()[:400]


bearer = {"Authorization": "Bearer " + token}
_, me = call("GET", "/api/v1/me", headers=bearer)
org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
ws = next(w["id"] for w in call("GET", f"/api/v1/orgs/{org}/workspaces", headers=bearer)[1]["items"] if w["name"] == args.workspace)
_, session = call("POST", f"/api/v1/workspaces/{ws}/superset-ui/session", {}, bearer)
port = urllib.parse.urlsplit(api).port or 80
host = {"Host": f"s-{ws}.localhost:{port}"}
exchange = urllib.request.Request(api + f"/superset-ui/exchange?quiet=1&ticket={session['ticket']}", headers=host)
with urllib.request.urlopen(exchange, timeout=60) as r:
    cookie = (r.headers.get("Set-Cookie") or "").split(";")[0]
if not cookie.startswith("loamz_su="):
    sys.exit("no Dashboards session: is Superset up (scripts/dev.sh)?")
host["Cookie"] = cookie


def su(method, path, body=None):
    status, answer = call(method, "/superset-ui/api/v1/" + path, body, host)
    if status >= 300:
        sys.exit(f"{method} {path} -> {status}: {answer!r}")
    return answer


def rison(value):
    return urllib.parse.quote(value, safe="")


def existing(kind, column, value):
    found = su("GET", f"{kind}/?q=" + rison(f"(filters:!((col:{column},opr:eq,value:'{value}')))"))
    return found["result"][0]["id"] if found["count"] else None


database = su("GET", "database/")["result"]
database = next(d["id"] for d in database if d["database_name"] == f"loamz-{ws}")


def dataset_for(name, catalog, schema, sql):
    found = existing("dataset", "table_name", name)
    if found:
        return found
    dataset = su(
        "POST", "dataset/",
        {"database": database, "catalog": catalog, "schema": schema, "table_name": name, "sql": sql},
    )["id"]
    return dataset["id"] if isinstance(dataset, dict) else dataset


def metric(sql, label):
    return {"expressionType": "SQL", "sqlExpression": sql, "label": label}


def chart(name, viz, dataset, params):
    found = existing("chart", "slice_name", name)
    if found:
        return found
    params = {"datasource": f"{dataset}__table", "viz_type": viz, "adhoc_filters": [], "row_limit": 1000, **params}
    return su(
        "POST", "chart/",
        {"slice_name": name, "viz_type": viz, "datasource_id": dataset, "datasource_type": "table", "params": json.dumps(params)},
    )["id"]


def dashboard(title, slug, charts, *, layout=False):
    dash = existing("dashboard", "dashboard_title", title)
    created = dash is None
    if created:
        dash = su("POST", "dashboard/", {"dashboard_title": title, "slug": slug, "published": True})["id"]
    for item in charts:
        su("PUT", f"chart/{item}", {"dashboards": [dash]})
    if created and layout:
        position = {
            "DASHBOARD_VERSION_KEY": "v2",
            "ROOT_ID": {"id": "ROOT_ID", "type": "ROOT", "children": ["GRID_ID"]},
            "GRID_ID": {"id": "GRID_ID", "type": "GRID", "children": []},
        }
        for item in charts:
            row, component = f"ROW-{item}", f"CHART-{item}"
            position["GRID_ID"]["children"].append(row)
            position[row] = {"id": row, "type": "ROW", "parents": ["ROOT_ID", "GRID_ID"], "children": [component]}
            position[component] = {
                "id": component, "type": "CHART", "parents": ["ROOT_ID", "GRID_ID", row], "children": [],
                "meta": {"chartId": item, "width": 12, "height": 36},
            }
        su("PUT", f"dashboard/{dash}", {"position_json": json.dumps(position)})
    return dash


def query_chart(dataset, columns, aggregation):
    answer = su("POST", "chart/data", {
        "datasource": {"id": dataset, "type": "table"},
        "queries": [{"columns": columns, "metrics": [aggregation], "row_limit": 1000}],
        "result_format": "json", "result_type": "full", "force": True,
    })
    query = answer["result"][0]
    if query.get("status") != "success":
        sys.exit(f"Superset did not query the system dataset: {query.get('error')}")
    return len(query["data"])


def system_dashboard():
    suffix = ws[:8]
    series = [
        (
            "Runs per day by state", "compute",
            "SELECT CAST(to_timestamp(CAST(finished AS DOUBLE) / 1000) AS DATE) AS day, state FROM system.compute.runs",
            "echarts_timeseries_bar", "day", ["state"], ["day", "state"], metric("COUNT(*)", "Runs"),
        ),
        (
            "Estimated gateway cost by endpoint", "ai",
            "SELECT endpoint, cost_microusd FROM system.ai.gateway_calls",
            "echarts_timeseries_bar", "endpoint", [], ["endpoint"], metric("SUM(cost_microusd) / 1000000.0", "Estimated USD"),
        ),
        (
            "AI calls by person", "ai",
            "SELECT person FROM system.ai.gateway_calls UNION ALL SELECT person FROM system.ai.serving_calls",
            "echarts_timeseries_bar", "person", [], ["person"], metric("COUNT(*)", "Calls"),
        ),
    ]
    charts = []
    for index, (name, schema, sql, viz, axis, groupby, columns, aggregation) in enumerate(series):
        dataset = dataset_for(f"system_activity_{index}_{suffix}", "system", schema, sql)
        charts.append(chart(f"{name} ({suffix})", viz, dataset, {
            "x_axis": axis, "groupby": groupby, "metrics": [aggregation], "orientation": "vertical",
        }))
        rows = query_chart(dataset, columns, aggregation)
        print(f"{name}: Superset returned {rows} groups")
    title = f"Workspace activity ({suffix})"
    dash = dashboard(title, f"workspace-activity-{suffix}", charts, layout=True)
    print(f"dashboard '{title}' ({dash}) with {len(charts)} charts")


if args.system:
    system_dashboard()
    sys.exit(0)

SOURCE = (
    "SELECT trip_id, CAST(CAST(pickup_ts AS TIMESTAMP) AS DATE) AS day, CAST(hour(CAST(pickup_ts AS TIMESTAMP)) AS INTEGER) AS pickup_hour, "
    "CAST(round(distance) AS INTEGER) AS miles, distance, fare FROM nyc.main.trips"
)
dataset = dataset_for(f"taxi_trips_{ws[:8]}", "nyc", "main", SOURCE)
fares = metric("SUM(fare)", "Fares")
charts = [
    chart("Trips", "big_number_total", dataset, {"metric": metric("COUNT(*)", "Trips")}),
    chart("Fares", "big_number_total", dataset, {"metric": fares}),
    chart("Average fare", "big_number_total", dataset, {"metric": metric("AVG(fare)", "Average fare")}),
    chart("Trips by hour", "echarts_timeseries_bar", dataset, {"x_axis": "pickup_hour", "metrics": [metric("COUNT(*)", "Trips")], "groupby": [], "orientation": "vertical"}),
    chart("Average fare by distance", "echarts_timeseries_line", dataset, {"x_axis": "miles", "metrics": [metric("AVG(fare)", "Average fare")], "groupby": []}),
    chart("Trips by day", "pie", dataset, {"groupby": ["day"], "metric": metric("COUNT(*)", "Trips"), "donut": True, "show_labels": True}),
]
title = "Taxi trips"
dashboard(title, f"taxi-{ws[:8]}", charts)
have = {q["label"] for q in su("GET", "saved_query/?q=" + rison("(page_size:100)"))["result"]}
for label, sql in [
    ("Trips per hour", "SELECT date_trunc('hour', CAST(pickup_ts AS TIMESTAMP)) AS hour, count(*) AS trips FROM nyc.main.trips GROUP BY 1 ORDER BY 1"),
    ("Fare by distance", "SELECT round(distance) AS miles, avg(fare) AS avg_fare FROM nyc.main.trips GROUP BY 1 ORDER BY 1"),
    ("Longest trips", "SELECT * FROM nyc.main.trips ORDER BY distance DESC LIMIT 20"),
]:
    if label not in have:
        su("POST", "saved_query/", {"db_id": database, "catalog": "nyc", "schema": "main", "label": label, "sql": sql})
print(f"dashboard '{title}' with {len(charts)} charts and 3 saved queries in acme / Main: open Dashboards or the SQL editor in the console")
