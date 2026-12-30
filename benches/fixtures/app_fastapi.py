"""Identical FastAPI benchmark app for Uvicorn (+uvloop), Granian, and Boelen `@py`.

Supports all 5 scenarios in `docs/project/benchmark-spec.md`:
- S1: GET /hello, GET /py/hello ("Hello JSON", no cache)
- S2: GET /native/hello, GET /native/calc, GET /py/hello (Strangler-Fig baseline)
- S3: GET /api/protected (HS256 JWT verification in Python for baseline & Nginx OSS + Granian),
      POST /api/upload (body limit enforcement in Python when no edge proxy is present)
- S4: GET/PUT/POST /api/items/{item_id} with monotonic `version` (for deterministic read-your-writes
      `stale_read == 0` checks) and optional Redis cache when `REDIS_URL` is configured
- S5: GET /ping + GET /compute (heavy compute executed via `asyncio.to_thread`)
"""

from __future__ import annotations

import array
import asyncio
import base64
import hashlib
import hmac
import json
import os
import threading
import time
from typing import Any

from fastapi import FastAPI, Header, HTTPException, Request, Response
from fastapi.responses import JSONResponse

JWT_SECRET = os.environ.get("JWT_SECRET", "boelen-bench-secret-do-not-use-in-prod").encode("utf-8")
MAX_BODY_BYTES = int(os.environ.get("MAX_BODY_BYTES", str(64 * 1024)))
REDIS_URL = os.environ.get("REDIS_URL", "")

app = FastAPI(title="Boelen Benchmark Fixture", version="0.1.0")

# Metrics for honest audit verification (S3/S4).
_metrics_lock = threading.Lock()
_state = {
    "py_worker_hits": 0,
    "invalid_jwt_hits": 0,
    "oversized_body_hits": 0,
    "origin_hits": 0,
    "cache_hits": 0,
    "cache_misses": 0,
    "item_version": 1,
}

# Optional Redis client for S4 multi-node reference comparison.
_redis_client: Any = None
if REDIS_URL:
    try:
        import redis  # type: ignore[import-not-found]

        _redis_client = redis.Redis.from_url(REDIS_URL, decode_responses=True)
    except Exception:
        _redis_client = None


def _inc(key: str, delta: int = 1) -> int:
    with _metrics_lock:
        _state[key] += delta
        return _state[key]


def _b64url_decode(data: str) -> bytes:
    pad = "=" * (-len(data) % 4)
    return base64.urlsafe_b64decode(data + pad)


def verify_hs256_jwt(token: str) -> tuple[bool, str]:
    """Minimal dependency-free HS256 JWT verifier (rejects `alg: none` and expired tokens)."""
    parts = token.split(".")
    if len(parts) != 3:
        return False, "malformed"
    header_b64, payload_b64, sig_b64 = parts
    try:
        hdr = json.loads(_b64url_decode(header_b64).decode("utf-8"))
        if hdr.get("alg") != "HS256":
            return False, "unsupported_alg"
        signing_input = f"{header_b64}.{payload_b64}".encode("ascii")
        expected_sig = hmac.new(JWT_SECRET, signing_input, hashlib.sha256).digest()
        actual_sig = _b64url_decode(sig_b64)
        if not hmac.compare_digest(expected_sig, actual_sig):
            return False, "bad_signature"
        claims = json.loads(_b64url_decode(payload_b64).decode("utf-8"))
        exp = claims.get("exp")
        if exp is not None and float(exp) < time.time():
            return False, "expired"
        return True, "valid"
    except Exception:
        return False, "invalid"


@app.get("/health")
async def health() -> Response:
    return Response(content="ok", media_type="text/plain")


@app.get("/_bench/metrics")
async def metrics() -> JSONResponse:
    with _metrics_lock:
        return JSONResponse(dict(_state))


@app.post("/_bench/reset")
async def reset_metrics() -> JSONResponse:
    with _metrics_lock:
        for k in _state:
            if k != "item_version":
                _state[k] = 0
    return JSONResponse({"reset": True})


# --- S1 & S2 ---
@app.get("/")
@app.get("/hello")
@app.get("/py/hello")
async def py_hello() -> JSONResponse:
    _inc("py_worker_hits")
    return JSONResponse({"tier": "py", "message": "hello"})


@app.get("/native/hello")
async def native_hello_baseline() -> JSONResponse:
    _inc("py_worker_hits")
    return JSONResponse({"tier": "py-baseline", "message": "hello"})


@app.get("/native/calc")
async def native_calc_baseline(
    price: float = 100.0,
    qty: int = 2,
    discount_pct: float = 10.0,
) -> JSONResponse:
    _inc("py_worker_hits")
    total = price * qty * (1.0 - discount_pct / 100.0)
    return JSONResponse({"tier": "py-baseline", "total": total})


# --- S3: Edge Defense baseline (Python-side JWT & body limit) ---
@app.get("/api/protected")
async def edge_protected(authorization: str | None = Header(default=None)) -> JSONResponse:
    _inc("py_worker_hits")
    if not authorization or not authorization.lower().startswith("bearer "):
        _inc("invalid_jwt_hits")
        raise HTTPException(status_code=401, detail="missing bearer token")
    token = authorization.split(" ", 1)[1].strip()
    ok, reason = verify_hs256_jwt(token)
    if not ok:
        _inc("invalid_jwt_hits")
        raise HTTPException(status_code=401, detail=f"invalid token: {reason}")
    return JSONResponse({"ok": True, "tier": "py"})


@app.post("/api/upload")
async def edge_upload(request: Request) -> JSONResponse:
    _inc("py_worker_hits")
    total = 0
    async for chunk in request.stream():
        total += len(chunk)
        if total > MAX_BODY_BYTES:
            _inc("oversized_body_hits")
            raise HTTPException(status_code=413, detail="payload too large")
    return JSONResponse({"ok": True, "bytes": total})


# --- S4: Read-Heavy API & Cache Stampede ---
@app.get("/api/items/{item_id}")
async def get_item(item_id: int) -> JSONResponse:
    cache_key = f"item:{item_id}"
    if _redis_client is not None:
        try:
            cached = _redis_client.get(cache_key)
            if cached is not None:
                _inc("cache_hits")
                data = json.loads(cached)
                return JSONResponse(data, headers={"x-cache": "HIT"})
        except Exception:
            pass
        _inc("cache_misses")

    _inc("origin_hits")
    with _metrics_lock:
        version = _state["item_version"]
    payload = {
        "id": item_id,
        "version": version,
        "tier": "redis-origin" if _redis_client is not None else "py-origin",
    }
    if _redis_client is not None:
        try:
            _redis_client.setex(cache_key, 30, json.dumps(payload))
        except Exception:
            pass
    return JSONResponse(
        payload,
        headers={
            "x-cache": "MISS",
            "Surrogate-Key": f"item:{item_id} catalog",
            "Cache-Control": "public, max-age=30",
        },
    )


@app.put("/api/items/{item_id}")
@app.post("/api/items/{item_id}")
async def update_item(item_id: int) -> JSONResponse:
    new_version = _inc("item_version", 1)
    if _redis_client is not None:
        try:
            _redis_client.delete(f"item:{item_id}")
        except Exception:
            pass
    return JSONResponse(
        {
            "id": item_id,
            "version": new_version,
            "invalidated_keys": [f"item:{item_id}", "catalog"],
        }
    )


# --- S5: Concurrent async compute + /ping tail latency ---
def _pure_py_dot(xs: array.array[float], ys: array.array[float]) -> float:
    acc = 0.0
    for a, b in zip(xs, ys):
        acc += a * b
    return acc


@app.get("/ping")
async def ping() -> JSONResponse:
    return JSONResponse({"ok": True})


@app.get("/compute")
async def compute(n: int = 50_000) -> JSONResponse:
    xs = array.array("d", [float(i % 100) * 0.5 for i in range(n)])
    ys = array.array("d", [float((i + 7) % 100) * 0.25 for i in range(n)])
    result = await asyncio.to_thread(_pure_py_dot, xs, ys)
    return JSONResponse({"n": n, "result": result})
