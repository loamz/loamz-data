#!/usr/bin/env python3
"""Fills Dashboards in the development workspace Main with a taxi dashboard over nyc.main.trips, and SQL Lab with three saved queries (scripts/sample_data.py makes it), through the real door: ana opens a Dashboards session, and datasets, charts and the dashboard are made with her cookie, so every query runs
as her. Development only; run after scripts/dev.sh is up and scripts/dev-sample.py has run. Safe to run again: what is there is kept.
  scripts/dev-dashboards.py [http://127.0.0.1:8020]"""
import json, os, subprocess, sys, urllib.error, urllib.parse, urllib.request

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
api = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:8020"
token = subprocess.check_output([sys.executable, os.path.join(ROOT, "deploy/dev/token.py"), "ana"], text=True).strip()


def call(method, path, body=None, headers=None, opener=None):
    data = json.dumps(body).encode() if body is not None else None
    h = {"Content-Type": "application/json", **(headers or {})}
    req = urllib.request.Request(api + path, data=data, method=method, headers=h)
    try:
        with (opener or urllib.request.build_opener()).open(req, timeout=300) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw[:1] in (b"{", b"[") else raw)
    except urllib.error.HTTPError as e:
        return e.code, e.read()[:400]


bearer = {"Authorization": "Bearer " + token}
_, me = call("GET", "/api/v1/me", headers=bearer)
org = next(o["id"] for o in me["orgs"] if o["alias"] == "acme")
ws = next(w["id"] for w in call("GET", f"/api/v1/orgs/{org}/workspaces", headers=bearer)[1]["items"] if w["name"] == "Main")
_, session = call("POST", f"/api/v1/workspaces/{ws}/superset-ui/session", {}, bearer)
host = {"Host": f"s-{ws}.localhost:8020"}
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

SOURCE = (
    "SELECT trip_id, CAST(CAST(pickup_ts AS TIMESTAMP) AS DATE) AS day, CAST(hour(CAST(pickup_ts AS TIMESTAMP)) AS INTEGER) AS pickup_hour, "
    "CAST(round(distance) AS INTEGER) AS miles, distance, fare FROM nyc.main.trips"
)
dataset = existing("dataset", "table_name", f"taxi_trips_{ws[:8]}") or su(
    "POST", "dataset/", {"database": database, "catalog": "nyc", "schema": "main", "table_name": f"taxi_trips_{ws[:8]}", "sql": SOURCE}
)["id"]
if isinstance(dataset, dict):
    dataset = dataset["id"]
datasource = f"{dataset}__table"


def metric(sql, label):
    return {"expressionType": "SQL", "sqlExpression": sql, "label": label}


def chart(name, viz, params):
    if existing("chart", "slice_name", name):
        return existing("chart", "slice_name", name)
    params = {"datasource": datasource, "viz_type": viz, "adhoc_filters": [], "row_limit": 1000, **params}
    return su(
        "POST",
        "chart/",
        {"slice_name": name, "viz_type": viz, "datasource_id": dataset, "datasource_type": "table", "params": json.dumps(params)},
    )["id"]


fares = metric("SUM(fare)", "Fares")
charts = [
    chart("Trips", "big_number_total", {"metric": metric("COUNT(*)", "Trips")}),
    chart("Fares", "big_number_total", {"metric": fares}),
    chart("Average fare", "big_number_total", {"metric": metric("AVG(fare)", "Average fare")}),
    chart("Trips by hour", "echarts_timeseries_bar", {"x_axis": "pickup_hour", "metrics": [metric("COUNT(*)", "Trips")], "groupby": [], "orientation": "vertical"}),
    chart("Average fare by distance", "echarts_timeseries_line", {"x_axis": "miles", "metrics": [metric("AVG(fare)", "Average fare")], "groupby": []}),
    chart("Trips by day", "pie", {"groupby": ["day"], "metric": metric("COUNT(*)", "Trips"), "donut": True, "show_labels": True}),
]
title = "Taxi trips"
dash = existing("dashboard", "dashboard_title", title)
if not dash:
    dash = su("POST", "dashboard/", {"dashboard_title": title, "slug": f"taxi-{ws[:8]}", "published": True})["id"]
for c in charts:
    su("PUT", f"chart/{c}", {"dashboards": [dash]})
have = {q["label"] for q in su("GET", "saved_query/?q=" + rison("(page_size:100)"))["result"]}
for label, sql in [
    ("Trips per hour", "SELECT date_trunc('hour', CAST(pickup_ts AS TIMESTAMP)) AS hour, count(*) AS trips FROM nyc.main.trips GROUP BY 1 ORDER BY 1"),
    ("Fare by distance", "SELECT round(distance) AS miles, avg(fare) AS avg_fare FROM nyc.main.trips GROUP BY 1 ORDER BY 1"),
    ("Longest trips", "SELECT * FROM nyc.main.trips ORDER BY distance DESC LIMIT 20"),
]:
    if label not in have:
        su("POST", "saved_query/", {"db_id": database, "catalog": "nyc", "schema": "main", "label": label, "sql": sql})
print(f"dashboard '{title}' with {len(charts)} charts and 3 saved queries in acme / Main: open Dashboards or the SQL editor in the console")
