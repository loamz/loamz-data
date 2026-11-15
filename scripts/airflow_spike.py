"""The spike of proposal 0014: two people of two teams against a real Airflow 3.4 running our auth manager. Run it through scripts/airflow-spike.sh."""
import json, time, urllib.request, urllib.error, jwt
from airflow.configuration import conf
secret=conf.get("api_auth","jwt_secret"); aud=conf.get("api_auth","jwt_audience",fallback=None); iss=conf.get("api_auth","jwt_issuer",fallback=None); alg=conf.get("api_auth","jwt_algorithm",fallback="HS512")
if alg=="GUESS": alg="HS512"
def mint(sub,teams,see=(),run=(),edit=()):
    now=int(time.time()); c={"sub":sub,"name":sub,"teams":list(teams),"see":list(see),"run":list(run),"edit":list(edit),"iat":now,"nbf":now,"exp":now+600}
    c["aud"]=aud or "apache-airflow"
    if iss: c["iss"]=iss
    return jwt.encode(c,secret,algorithm=alg)
def get(path,tok,method="GET",body=None):
    r=urllib.request.Request("http://127.0.0.1:8091"+path,method=method,headers={"Authorization":"Bearer "+tok,"Content-Type":"application/json"},data=json.dumps(body).encode() if body is not None else None)
    try:
        with urllib.request.urlopen(r,timeout=20) as x: return x.status,x.read()[:160]
    except urllib.error.HTTPError as e: return e.code,e.read()[:120]
ana=mint("ana",["team-a"],see=["orders_a"],run=["orders_a"],edit=["orders_a"])
bob=mint("bob",["team-b"],see=["orders_b"])
none=mint("zed",[])
def dagids(tok):
    s,b=get("/api/v2/dags",tok);
    try: return s,[d["dag_id"] for d in json.loads(b if len(b)<160 else get("/api/v2/dags",tok)[1])["dags"]]
    except Exception: return s,b
import urllib.request as u
def full(path,tok):
    r=u.Request("http://127.0.0.1:8091"+path,headers={"Authorization":"Bearer "+tok})
    try:
        with u.urlopen(r) as x: return x.status,json.load(x)
    except urllib.error.HTTPError as e: return e.code,e.read()[:100]
for who,t in [("ana",ana),("bob",bob),("zed",none)]:
    s,d=full("/api/v2/dags",t); print(who,"list",s,[x["dag_id"] for x in d["dags"]] if s==200 else d)
for who,t in [("ana",ana),("bob",bob)]:
    for dag in ["orders_a","orders_b"]:
        print(who,"get",dag,full(f"/api/v2/dags/{dag}",t)[0], "runs",full(f"/api/v2/dags/{dag}/dagRuns",t)[0])
for p in ["/api/v2/connections","/api/v2/variables","/api/v2/pools","/api/v2/config","/api/v2/plugins","/api/v2/providers","/api/v2/assets","/api/v2/eventLogs","/api/v2/dagSources/x","/api/v2/importErrors","/api/v2/dagStats","/api/v2/monitor/health","/api/v2/version"]:
    print("ana",p,full(p,ana)[0])
print("trigger a by ana",get("/api/v2/dags/orders_a/dagRuns",ana,"POST",{"logical_date":None})[0])
print("trigger a by bob",get("/api/v2/dags/orders_a/dagRuns",bob,"POST",{"logical_date":None})[0])
print("ui dags ana",[x["dag_id"] for x in full("/ui/dags",ana)[1]["dags"]] if full("/ui/dags",ana)[0]==200 else full("/ui/dags",ana))
print("ui menu",full("/ui/auth/menus",ana))
print("---- leak checks")
for who,t in [("ana",ana),("bob",bob)]:
    s,d=full("/api/v2/eventLogs",t); print(who,"eventLogs",s,sorted({e.get("dag_id") for e in d["event_logs"]}))
    s,d=full("/api/v2/dagStats",t); print(who,"dagStats",s,[x["dag_id"] for x in d["dags"]])
    s,d=full("/api/v2/dags/~/dagRuns",t); print(who,"all runs",s,sorted({r["dag_id"] for r in d["dag_runs"]}) if s==200 else d)
    s,d=full("/api/v2/dags/~/dagRuns/~/taskInstances",t); print(who,"all TIs",s,sorted({r["dag_id"] for r in d["task_instances"]}) if s==200 else d)
    for ep in ["/ui/grid/structure/orders_a","/ui/dags/orders_a/latest_run","/api/v2/dags/orders_a/tasks","/api/v2/dags/orders_a/dagVersions","/api/v2/dagWarnings","/ui/dependencies","/ui/dashboard/historical_metrics_data?start_date=2020-01-01T00:00:00Z","/ui/structure/structure_data?dag_id=orders_a","/ui/config","/ui/teams"]:
        print(who,ep.split("?")[0],full(ep,t)[0])
print("---- payloads (bob)")
for ep in ["/ui/teams","/ui/config","/ui/dashboard/historical_metrics_data?start_date=2020-01-01T00:00:00Z","/ui/dependencies","/api/v2/dagWarnings"]:
    s,d=full(ep,bob); print(ep.split("?")[0],s,json.dumps(d)[:420])
