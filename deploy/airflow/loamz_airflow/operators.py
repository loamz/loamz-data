"""The one operator every Loamz pipeline step uses (proposal 0014).

A step is not code that runs here: it is a request to the Data server, which holds what the step runs and makes the run as the pipeline's
owner with their rights as they are now. This operator asks, waits, and returns how it went. It holds one key, which can ask for the steps of
pipelines to run and how they went, and nothing else; Airflow's workers never hold a person's token or the storage keys.
"""

from __future__ import annotations

import asyncio
import json
import os
import time
import urllib.error
import urllib.request
from collections.abc import AsyncIterator
from typing import TYPE_CHECKING, Any

from airflow.sdk import BaseOperator
from airflow.triggers.base import BaseTrigger, TriggerEvent

if TYPE_CHECKING:
    from airflow.sdk import Context

_POLL_SECONDS = 2.0
_WAIT_LIMIT_SECONDS = 4 * 3600


class LoamzStepFailed(Exception):
    """The run a step made did not succeed."""


def _call(method: str, path: str, body: dict[str, Any] | None = None) -> dict[str, Any]:
    base = os.environ["LOAMZ_DATA_URL"].rstrip("/")
    key = os.environ["LOAMZ_STEP_KEY"]
    request = urllib.request.Request(
        base + path,
        method=method,
        data=json.dumps(body).encode() if body is not None else None,
        headers={"Authorization": f"Bearer {key}", "Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:  # noqa: S310 - the address is the operator's own setting
            return json.load(response)
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")[:400]
        raise LoamzStepFailed(f"the Data server answered {error.code}: {detail}") from None


class LoamzStepTrigger(BaseTrigger):
    """Waits, in the triggerer, for the run a step made. While it waits the task holds no worker slot, so thousands of steps may wait on one small Airflow."""

    def __init__(self, run_id: str, deadline_epoch: float) -> None:
        super().__init__()
        self.run_id = run_id
        self.deadline_epoch = deadline_epoch

    def serialize(self) -> tuple[str, dict[str, Any]]:
        return "loamz_airflow.operators.LoamzStepTrigger", {"run_id": self.run_id, "deadline_epoch": self.deadline_epoch}

    async def run(self) -> AsyncIterator[TriggerEvent]:
        while True:
            try:
                status = await asyncio.to_thread(_call, "GET", f"/api/v1/airflow/steps/{self.run_id}")
            except LoamzStepFailed as error:
                yield TriggerEvent({"finished": True, "state": "error", "error": str(error), "run_id": self.run_id})
                return
            except Exception:  # noqa: BLE001 - the Data server may be restarting: ask again, the deadline bounds it
                status = {"finished": False}
            if status.get("finished"):
                yield TriggerEvent({**status, "run_id": self.run_id})
                return
            if time.time() > self.deadline_epoch:
                yield TriggerEvent({"finished": True, "state": "timed_out", "error": "the step did not finish in time", "run_id": self.run_id})
                return
            await asyncio.sleep(_POLL_SECONDS)


class LoamzStep(BaseOperator):
    """Runs one step of one pipeline on the Data server and waits for it (deferred: no worker slot is held while it runs)."""

    template_fields: tuple[str, ...] = ()

    def __init__(self, *, pipeline: str, step: str, **kwargs: Any) -> None:
        super().__init__(**kwargs)
        self.pipeline = pipeline
        self.step = step

    def execute(self, context: Context) -> None:
        ti = context["ti"]
        # One key for one try of one step of one run: asked again after a lost answer, the server returns the run it made.
        run_key = f"{context['run_id']}:{self.step}:{ti.try_number}"
        # What the run was started with (the pipeline's parameters); the server checks them again against the definition.
        conf = getattr(context["dag_run"], "conf", None) or {}
        params = conf.get("params") if isinstance(conf, dict) else None
        body: dict[str, Any] = {"pipeline": self.pipeline, "step": self.step, "run_key": run_key}
        if isinstance(params, dict):
            body["params"] = params
        sent = _call("POST", "/api/v1/airflow/steps", body)
        run_id = sent["run_id"]
        self.log.info("step %s is run %s on the Data server", self.step, run_id)
        self.defer(trigger=LoamzStepTrigger(run_id, time.time() + _WAIT_LIMIT_SECONDS), method_name="finished")

    def finished(self, context: Context, event: dict[str, Any]) -> str:
        run_id = str(event.get("run_id") or event.get("id") or "")
        if event.get("state") != "succeeded":
            raise LoamzStepFailed(f"run {run_id} {event.get('state')}: {event.get('error') or 'see the run in the console'}")
        return run_id
