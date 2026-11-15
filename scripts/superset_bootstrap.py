"""Spike only: two workspaces, each with its own database, a dataset, a chart and a published dashboard, made the way the Data server will make them
(never by a person). `python superset_bootstrap.py <folder>`; needs the spike's environment (see scripts/superset-spike.sh)."""
import json, os, sqlite3, sys

from superset.app import create_app

folder = sys.argv[1]
app = create_app()
with app.app_context():
    from superset import db
    from superset.connectors.sqla.models import SqlaTable
    from superset.models.core import Database
    from superset.models.dashboard import Dashboard
    from superset.models.slice import Slice

    made = {}
    for ws, rows in (("wsa", [("north", 10), ("south", 20)]), ("wsb", [("east", 5), ("west", 7)])):
        path = os.path.join(folder, f"{ws}.db")
        con = sqlite3.connect(path)
        con.execute(f"create table sales_{ws} (region text, amount integer)")
        con.executemany(f"insert into sales_{ws} values (?, ?)", rows)
        con.execute(f"create table extra_{ws} (k text)")
        con.commit()
        con.close()
        database = Database(database_name=f"loamz-{ws}", sqlalchemy_uri=f"sqlite:///{path}", expose_in_sqllab=True, allow_dml=False)
        db.session.add(database)
        db.session.commit()
        table = SqlaTable(table_name=f"sales_{ws}", database=database, schema=None)
        db.session.add(table)
        db.session.commit()
        table.fetch_metadata()
        chart = Slice(slice_name=f"{ws} sales", datasource_type="table", datasource_id=table.id, datasource_name=f"sales_{ws}", viz_type="table", params=json.dumps({"viz_type": "table"}))
        db.session.add(chart)
        db.session.commit()
        dash = Dashboard(dashboard_title=f"{ws} dashboard", slug=f"{ws}-dash", published=True, slices=[chart], json_metadata="{}")
        db.session.add(dash)
        db.session.commit()
        made[ws] = {"database": database.id, "dataset": table.id, "chart": chart.id, "dashboard": dash.id}
    json.dump(made, open(os.path.join(folder, "made.json"), "w"))
    print("bootstrapped", made)
