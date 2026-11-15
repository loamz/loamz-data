"""Airflow's access decisions, made from what Loamz put in the person's token (proposal 0014).

The Data server signs a short token for the person (their name, their workspace as a team, and the pipelines they may see, run and edit). This
manager believes only that token, and answers every question Airflow's UI and API ask from it. Anything it does not know how to answer is
refused. Connections, variables, pools, configuration, plugins, providers and the administrative views are refused for everyone: pipelines are
data written by the server, and the steps they run reach Loamz through their own credentials.
"""

from __future__ import annotations

import os
from typing import TYPE_CHECKING, Any

from airflow.api_fastapi.auth.managers.base_auth_manager import BaseAuthManager
from airflow.api_fastapi.auth.managers.models.base_user import BaseUser
from airflow.api_fastapi.common.types import MenuItem

if TYPE_CHECKING:
    from airflow.api_fastapi.auth.managers.base_auth_manager import ResourceMethod
    from airflow.api_fastapi.auth.managers.models.resource_details import (
        AccessView,
        AssetAliasDetails,
        AssetDetails,
        ConfigurationDetails,
        ConnectionDetails,
        DagAccessEntity,
        DagDetails,
        PoolDetails,
        TeamDetails,
        VariableDetails,
    )


class LoamzUser(BaseUser):
    """A person, with the pipelines (Dag ids) they may see, run and edit."""

    def __init__(self, *, sub: str, name: str, teams: list[str], see: set[str], run: set[str], edit: set[str]) -> None:
        self.sub, self.name, self.teams = sub, name, teams
        self.see, self.run, self.edit = see, run, edit

    def get_id(self) -> str:
        return self.sub

    def get_name(self) -> str:
        return self.name


class LoamzAuthManager(BaseAuthManager[LoamzUser]):
    """Trusts only tokens the Data server signed; refuses what it cannot place."""

    def deserialize_user(self, token: dict[str, Any]) -> LoamzUser:
        return LoamzUser(
            sub=token["sub"],
            name=token.get("name") or token["sub"],
            teams=list(token.get("teams", [])),
            see=set(token.get("see", [])),
            run=set(token.get("run", [])),
            edit=set(token.get("edit", [])),
        )

    def serialize_user(self, user: LoamzUser) -> dict[str, Any]:
        return {"sub": user.sub, "name": user.name, "teams": user.teams, "see": sorted(user.see), "run": sorted(user.run), "edit": sorted(user.edit)}

    def get_url_login(self, **kwargs: Any) -> str:
        # Signing in happens at the Loamz door, never here.
        return "/loamz-sign-in-is-at-the-console"

    def _get_teams(self) -> set[str]:
        return {t for t in os.environ.get("LOAMZ_AIRFLOW_TEAMS", "").split(",") if t}

    # ---- Dags: the one thing a person may touch
    def is_authorized_dag(
        self, *, method: ResourceMethod, user: LoamzUser, access_entity: DagAccessEntity | None = None, details: DagDetails | None = None
    ) -> bool:
        if details is None or details.id is None:
            # Listing: allowed, the list is cut to their Dags by the ids below.
            return method == "GET" and bool(user.see | user.run | user.edit)
        if details.team_name is not None and details.team_name not in user.teams:
            return False
        if method == "GET":
            return details.id in (user.see | user.run | user.edit)
        if method == "POST":  # trigger, clear, mark: running things
            return details.id in (user.run | user.edit)
        return details.id in user.edit  # PUT, PATCH, DELETE: pausing, changing

    # ---- Everything global or administrative: refused
    def is_authorized_configuration(self, *, method: ResourceMethod, user: LoamzUser, details: ConfigurationDetails | None = None) -> bool:
        return False

    def is_authorized_connection(self, *, method: ResourceMethod, user: LoamzUser, details: ConnectionDetails | None = None) -> bool:
        return False

    def is_authorized_asset(self, *, method: ResourceMethod, user: LoamzUser, details: AssetDetails | None = None) -> bool:
        return False

    def is_authorized_asset_alias(self, *, method: ResourceMethod, user: LoamzUser, details: AssetAliasDetails | None = None) -> bool:
        return False

    def is_authorized_pool(self, *, method: ResourceMethod, user: LoamzUser, details: PoolDetails | None = None) -> bool:
        return False

    def is_authorized_variable(self, *, method: ResourceMethod, user: LoamzUser, details: VariableDetails | None = None) -> bool:
        return False

    def is_authorized_view(self, *, access_view: AccessView, user: LoamzUser, team_name: str | None = None) -> bool:
        return False

    def is_authorized_custom_view(self, *, method: ResourceMethod, resource_name: str, user: LoamzUser) -> bool:
        return False

    def is_authorized_team(self, *, method: ResourceMethod, user: LoamzUser, details: TeamDetails | None = None) -> bool:
        return method == "GET" and details is not None and details.name in user.teams

    def filter_authorized_menu_items(self, menu_items: list[MenuItem], *, user: LoamzUser) -> list[MenuItem]:
        return [item for item in menu_items if item == MenuItem.DAGS]
