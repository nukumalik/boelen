"""Opt-in JSON response helper for `@py` apps (zero stdlib monkey-patching).

Uses ``orjson`` automatically when installed, otherwise falls back to stdlib
``json`` with compact separators and strict ``allow_nan=False`` semantics.
"""

from __future__ import annotations

import json
from typing import Any

try:  # pragma: no cover - optional fast dependency
    import orjson as _orjson
except ImportError:  # pragma: no cover - stdlib fallback path
    _orjson = None


def encode_json(content: Any) -> bytes:
    """Serialize ``content`` to compact UTF-8 JSON bytes."""
    if _orjson is not None:
        return _orjson.dumps(content)
    return json.dumps(
        content,
        ensure_ascii=False,
        allow_nan=False,
        separators=(",", ":"),
    ).encode("utf-8")


class BoelenJSONResponse:
    """Drop-in opt-in response class compatible with FastAPI / Starlette.

    Works standalone without requiring FastAPI/Starlette to be installed so
    unit tests and plain ASGI apps can construct it directly.
    """

    media_type = "application/json"

    def __init__(
        self,
        content: Any,
        status_code: int = 200,
        headers: dict[str, str] | None = None,
        media_type: str | None = None,
    ) -> None:
        self.status_code = status_code
        self.media_type = media_type or self.media_type
        self.body = self.render(content)
        self.headers = dict(headers or {})
        self.headers.setdefault("content-type", self.media_type)
        self.headers.setdefault("content-length", str(len(self.body)))

    def render(self, content: Any) -> bytes:
        return encode_json(content)

    @property
    def backend(self) -> str:
        return "orjson" if _orjson is not None else "stdlib"
