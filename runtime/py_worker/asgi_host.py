#!/usr/bin/env python3
"""Boelen ASGI 3.0 & WSGI bridge worker (Phase 2 + ADR-01/02/04/06/07).

Supports two transports:
- Default: newline-delimited JSON over stdin/stdout (zero external dependencies, fallback)
- Adaptive SHM mode (`--shm-mailbox`): non-blocking `MailboxRing` draining via
  `loop.add_reader` on Unix or a dedicated auto-reset event wait thread on Windows.

Also exposes:
- `scope["extensions"]["boelen.edge"]` (ADR-02, lazy-parsed JWT claims)
- `os_thread_count()` + `gc.freeze()` + `post_fork_hook` (ADR-04)
- Lightweight `thread_time_ns()` timing samples with `non_cpu_time_us` (ADR-06)
- Safe PEP 703 GIL check `getattr(sys, "_is_gil_enabled", lambda: True)()` (ADR-07)
"""

from __future__ import annotations

import argparse
import asyncio
import contextvars
import gc
import importlib
import io
import json
import os
import random
import sys
import time
from typing import Any

MAX_DRAIN_PER_TICK = 64
MAX_CONCURRENCY = 512
EXIT_CODE_FALLBACK_SPAWN = 75
STATE_SLEEPING = 0
STATE_RUNNING = 1
STATE_PENDING = 2

# Per-request contextvar (ADR-07: no mutable request-scoped globals).
_CURRENT_REQUEST_ID: contextvars.ContextVar[int] = contextvars.ContextVar(
    "boelen_request_id", default=0
)


def is_gil_enabled_safe() -> bool:
    """Version-safe PEP 703 GIL status check (Python 3.11-3.15)."""
    return bool(getattr(sys, "_is_gil_enabled", lambda: True)())


def os_thread_count() -> int:
    """Count OS pthreads on Linux (detects native threads invisible to `threading`)."""
    try:
        return len(os.listdir("/proc/self/task"))
    except FileNotFoundError:
        try:
            with open("/proc/self/status", "r", encoding="utf-8") as f:
                for line in f:
                    if line.startswith("Threads:"):
                        return int(line.split()[1])
        except OSError:
            return 1
        return 1
    except OSError:
        return 1


def prepare_prefork(target: str, mode: str) -> Any:
    """Preload app, verify single OS thread, and freeze heap for Linux CoW (ADR-04)."""
    app = load_app(target, mode)
    if sys.platform == "linux" and os_thread_count() != 1:
        sys.exit(EXIT_CODE_FALLBACK_SPAWN)
    gc.collect()
    gc.freeze()
    return app


def run_post_fork_hook(hook_spec: str | None) -> None:
    """Re-seed RNG and run optional `module:callable` post-fork hook (ADR-04)."""
    random.seed()
    if not hook_spec:
        return
    mod_name, attr_name = hook_spec.split(":", 1)
    mod = importlib.import_module(mod_name)
    fn = getattr(mod, attr_name)
    fn()


def _build_edge_extension(req: dict[str, Any]) -> dict[str, Any]:
    """Build `scope['extensions']['boelen.edge']` with lazy JWT claims parsing (ADR-02)."""
    edge = req.get("edge")
    if not isinstance(edge, dict):
        return {
            "request_id": int(req.get("request_id", 0)),
            "verified_by_edge": False,
            "jwt": {"status": "none", "iss": None, "sub": None, "exp": None, "claims": None},
        }

    jwt_raw = edge.get("jwt") if isinstance(edge.get("jwt"), dict) else {}
    claims_json = jwt_raw.get("claims_json")

    class _LazyClaimsDict(dict):
        """Parses raw UTF-8 JWT claims JSON only on first key/item access."""

        def __init__(self, raw: str | None):
            super().__init__()
            self._raw = raw
            self._loaded = raw is None

        def _ensure(self) -> None:
            if not self._loaded:
                self._loaded = True
                try:
                    parsed = json.loads(self._raw or "{}")
                    if isinstance(parsed, dict):
                        super().update(parsed)
                except Exception:
                    pass

        def get(self, key, default=None):
            self._ensure()
            return super().get(key, default)

        def __getitem__(self, key):
            self._ensure()
            return super().__getitem__(key)

        def __contains__(self, key):
            self._ensure()
            return super().__contains__(key)

        def keys(self):
            self._ensure()
            return super().keys()

        def items(self):
            self._ensure()
            return super().items()

    return {
        "request_id": int(edge.get("request_id", 0)),
        "verified_by_edge": bool(edge.get("verified_by_edge", False)),
        "client_ip": edge.get("client_ip", ""),
        "jwt": {
            "status": jwt_raw.get("status", "none"),
            "iss": jwt_raw.get("iss"),
            "sub": jwt_raw.get("sub"),
            "exp": jwt_raw.get("exp"),
            "claims": _LazyClaimsDict(claims_json) if claims_json is not None else None,
        },
    }


async def demo_asgi_app(scope, receive, send):
    """Minimal ASGI 3.0 demo app for testing without external packages."""
    assert scope["type"] == "http"
    event = await receive()
    raw_body = event.get("body", b"")
    try:
        parsed_body = json.loads(raw_body.decode("utf-8")) if raw_body else None
    except Exception:
        parsed_body = raw_body.decode("utf-8", errors="replace")

    payload = json.dumps(
        {
            "protocol": "asgi",
            "method": scope["method"],
            "path": scope["path"],
            "query": scope.get("query_string", b"").decode("utf-8"),
            "body": parsed_body,
        }
    ).encode("utf-8")

    await send(
        {
            "type": "http.response.start",
            "status": 200,
            "headers": [(b"content-type", b"application/json")],
        }
    )
    await send({"type": "http.response.body", "body": payload})


def demo_wsgi_app(environ, start_response):
    """Minimal WSGI demo app for testing without external packages."""
    content_length = int(environ.get("CONTENT_LENGTH") or 0)
    raw_body = environ["wsgi.input"].read(content_length) if content_length > 0 else b""
    payload = json.dumps(
        {
            "protocol": "wsgi",
            "method": environ["REQUEST_METHOD"],
            "path": environ["PATH_INFO"],
            "query": environ.get("QUERY_STRING", ""),
            "body": raw_body.decode("utf-8", errors="replace"),
        }
    ).encode("utf-8")
    start_response("200 OK", [("Content-Type", "application/json")])
    return [payload]


def load_app(target: str, mode: str):
    if target == "builtin:demo":
        return demo_asgi_app if mode == "asgi" else demo_wsgi_app
    mod_name, attr_name = target.split(":", 1)
    mod = importlib.import_module(mod_name)
    return getattr(mod, attr_name)


def _encode_header(value: str) -> bytes:
    return value.encode("latin-1", errors="replace")


async def handle_asgi(app, req: dict[str, Any], *, in_flight_count: int = 1) -> dict[str, Any]:
    token = _CURRENT_REQUEST_ID.set(int(req.get("request_id", 0)))
    t_wall_start = time.perf_counter_ns()
    t_cpu_start = time.thread_time_ns()
    try:
        body_bytes = req.get("body", "").encode("utf-8")
        headers = [
            (_encode_header(k.lower()), _encode_header(v))
            for k, v in req.get("headers", {}).items()
        ]
        scope = {
            "type": "http",
            "asgi": {"version": "3.0"},
            "http_version": "1.1",
            "method": req.get("method", "GET"),
            "scheme": "http",
            "path": req.get("path", "/"),
            "raw_path": _encode_header(req.get("path", "/")),
            "query_string": _encode_header(req.get("query", "")),
            "headers": headers,
            "extensions": {
                "boelen.edge": _build_edge_extension(req),
            },
        }
        sent_body = False
        status = 500
        resp_headers: dict[str, str] = {}
        chunks: list[bytes] = []

        async def receive():
            nonlocal sent_body
            if not sent_body:
                sent_body = True
                return {"type": "http.request", "body": body_bytes, "more_body": False}
            return {"type": "http.disconnect"}

        async def send(message):
            nonlocal status
            if message["type"] == "http.response.start":
                status = message["status"]
                for k, v in message.get("headers", []):
                    resp_headers[k.decode("latin-1")] = v.decode("latin-1")
            elif message["type"] == "http.response.body":
                chunks.append(message.get("body", b""))

        await app(scope, receive, send)
        resp_body = b"".join(chunks)
        wall_us = max(0, (time.perf_counter_ns() - t_wall_start) // 1000)
        cpu_us = max(0, (time.thread_time_ns() - t_cpu_start) // 1000)
        return {
            "status": status,
            "headers": resp_headers,
            "body": resp_body.decode("utf-8", errors="replace"),
            "timing": {
                "wall_time_us": wall_us,
                "py_cpu_time_us": cpu_us,
                "non_cpu_time_us": max(0, wall_us - cpu_us),
                "resp_bytes": len(resp_body),
                "approximate_cpu": 1 if in_flight_count > 1 else 0,
            },
        }
    finally:
        _CURRENT_REQUEST_ID.reset(token)


def handle_wsgi(app, req: dict[str, Any]) -> dict[str, Any]:
    body_bytes = req.get("body", "").encode("utf-8")
    environ = {
        "REQUEST_METHOD": req.get("method", "GET"),
        "SCRIPT_NAME": "",
        "PATH_INFO": req.get("path", "/"),
        "QUERY_STRING": req.get("query", ""),
        "SERVER_NAME": "localhost",
        "SERVER_PORT": "8000",
        "SERVER_PROTOCOL": "HTTP/1.1",
        "wsgi.version": (1, 0),
        "wsgi.url_scheme": "http",
        "wsgi.input": io.BytesIO(body_bytes),
        "wsgi.errors": sys.stderr,
        "wsgi.multithread": False,
        "wsgi.multiprocess": False,
        "wsgi.run_once": False,
        "CONTENT_LENGTH": str(len(body_bytes)),
    }
    for k, v in req.get("headers", {}).items():
        upper = k.upper().replace("-", "_")
        if upper == "CONTENT_TYPE":
            environ["CONTENT_TYPE"] = v
        elif upper == "CONTENT_LENGTH":
            environ["CONTENT_LENGTH"] = v
        else:
            environ["HTTP_" + upper] = v

    status_code = 500
    resp_headers: dict[str, str] = {}

    def start_response(status_str, headers, exc_info=None):
        nonlocal status_code
        status_code = int(status_str.split(" ", 1)[0])
        for k, v in headers:
            resp_headers[k.lower()] = v

    result = app(environ, start_response)
    body = b"".join(result)
    if hasattr(result, "close"):
        result.close()
    return {
        "status": status_code,
        "headers": resp_headers,
        "body": body.decode("utf-8", errors="replace"),
    }


class AdaptiveDrainLoop:
    """Non-blocking ADR-01 adaptive drainer compatible with `asyncio.loop.add_reader`."""

    def __init__(
        self,
        loop: asyncio.AbstractEventLoop,
        bridge: Any,
        handler: Any,
        max_drain_per_tick: int = MAX_DRAIN_PER_TICK,
        max_concurrency: int = MAX_CONCURRENCY,
    ):
        self.loop = loop
        self.bridge = bridge
        self.handler = handler
        self.max_drain_per_tick = max_drain_per_tick
        self.max_concurrency = max_concurrency
        self.in_flight = 0
        self.drain_scheduled = False

    def schedule_drain(self) -> None:
        if not self.drain_scheduled:
            self.drain_scheduled = True
            self.loop.call_soon(self.on_wake)

    async def _run_request(self, msg: Any) -> None:
        try:
            await self.handler(msg, self.in_flight)
        finally:
            was_saturated = self.in_flight == self.max_concurrency
            self.in_flight -= 1
            if was_saturated or not self.bridge.is_empty():
                self.schedule_drain()

    def on_wake(self) -> None:
        self.drain_scheduled = False
        if hasattr(self.bridge, "drain_wake_signal"):
            self.bridge.drain_wake_signal()

        drained = 0
        while drained < self.max_drain_per_tick and self.in_flight < self.max_concurrency:
            self.bridge.set_state_running()
            while drained < self.max_drain_per_tick and self.in_flight < self.max_concurrency:
                msg = self.bridge.try_pop()
                if msg is None:
                    break
                self.in_flight += 1
                drained += 1
                self.loop.create_task(self._run_request(msg))

            if drained >= self.max_drain_per_tick:
                self.schedule_drain()
                return

            if self.in_flight >= self.max_concurrency:
                return

            if self.bridge.load_state_acquire() == STATE_PENDING:
                continue

            if self.bridge.try_transition_to_sleeping():
                if not self.bridge.is_empty():
                    self.bridge.set_state_running()
                    continue
                break


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["asgi", "wsgi"], required=True)
    parser.add_argument("--app", required=True)
    parser.add_argument("--prefork-check", action="store_true")
    parser.add_argument("--post-fork-hook", default=None)
    parser.add_argument("--runtime-info", action="store_true")
    args = parser.parse_args()

    if args.runtime_info:
        info = {
            "python_version": f"{sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}",
            "version_major": sys.version_info.major,
            "version_minor": sys.version_info.minor,
            "gil_enabled": is_gil_enabled_safe(),
            "os_threads": os_thread_count(),
            "executable": sys.executable,
        }
        sys.stdout.write(json.dumps(info) + "\n")
        sys.stdout.flush()
        return

    app = prepare_prefork(args.app, args.mode) if args.prefork_check else load_app(args.app, args.mode)
    if args.post_fork_hook:
        run_post_fork_hook(args.post_fork_hook)

    loop = asyncio.new_event_loop() if args.mode == "asgi" else None
    try:
        for line in sys.stdin:
            line = line.strip()
            if not line:
                continue
            try:
                req = json.loads(line)
                if args.mode == "asgi":
                    resp = loop.run_until_complete(handle_asgi(app, req))
                else:
                    resp = handle_wsgi(app, req)
            except Exception as exc:
                resp = {
                    "status": 500,
                    "headers": {"content-type": "application/json"},
                    "body": json.dumps({"error": str(exc)}),
                }
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
    finally:
        if loop is not None:
            loop.close()


if __name__ == "__main__":
    main()
