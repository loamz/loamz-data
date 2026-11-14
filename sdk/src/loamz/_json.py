"""The shape of what the API sends (JSON) and small helpers that narrow it, so no value is typed as "anything"."""

from __future__ import annotations

from typing import TypeAlias

JsonValue: TypeAlias = "str | int | float | bool | None | list[JsonValue] | dict[str, JsonValue]"
JsonObject: TypeAlias = "dict[str, JsonValue]"


def obj(value: object) -> JsonObject:
    """The value as a JSON object, or an empty one when it is not."""
    return value if isinstance(value, dict) else {}


def items(value: object, key: str = "items") -> list[JsonObject]:
    """The objects in `value[key]` (the API's list answers are `{"items": [...]}`)."""
    found = obj(value).get(key)
    return [i for i in found if isinstance(i, dict)] if isinstance(found, list) else []


def text(data: JsonObject, key: str, default: str = "") -> str:
    value = data.get(key)
    return value if isinstance(value, str) else default


def integer(data: JsonObject, key: str, default: int = 0) -> int:
    value = data.get(key)
    return value if isinstance(value, int) and not isinstance(value, bool) else default


def flag(data: JsonObject, key: str, default: bool = False) -> bool:
    value = data.get(key)
    return value if isinstance(value, bool) else default
