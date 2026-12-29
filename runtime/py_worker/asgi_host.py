#!/usr/bin/env python3
"""Minimal Uvicorn-free ASGI 3.0 & WSGI bridge worker for Boelen (Phase 2, F2-05).

Speaks newline-delimited JSON over stdin/stdout with zero external dependencies.
Supports loading any `module:callable` (FastAPI, Starlette, Flask) or `builtin:demo`.
"""

import argparse
import asyncio
import importlib
import io
import json
import sys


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


async def handle_asgi(app, req: dict) -> dict:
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
    }
    sent_body = False
    status = 500
    resp_headers = {}
    chunks = []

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
    return {
        "status": status,
        "headers": resp_headers,
        "body": b"".join(chunks).decode("utf-8", errors="replace"),
    }


def handle_wsgi(app, req: dict) -> dict:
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
    resp_headers = {}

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


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["asgi", "wsgi"], required=True)
    parser.add_argument("--app", required=True)
    args = parser.parse_args()

    app = load_app(args.app, args.mode)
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
