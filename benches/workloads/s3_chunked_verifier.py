#!/usr/bin/env python3
"""Companion raw-socket verifier for genuine `Transfer-Encoding: chunked` 413 checks (S3 / ADR-02).

Why this exists:
`k6` (Go `net/http`) automatically computes and attaches `Content-Length` on string/ArrayBuffer
POST bodies, so it does NOT reliably test streaming `Transfer-Encoding: chunked` without
`Content-Length`. This script writes raw HTTP/1.1 bytes over TCP with NO `Content-Length` header
and verifies that the SUT rejects oversized chunked uploads with HTTP 413.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import socket
import time
import urllib.parse


def make_hs256_jwt(secret: str, exp_offset_s: int = 3600) -> str:
    hdr = base64.urlsafe_b64encode(json.dumps({"alg": "HS256", "typ": "JWT"}).encode()).rstrip(b"=")
    pay = base64.urlsafe_b64encode(
        json.dumps({"sub": "chunked-verifier", "iss": "boelen", "exp": int(time.time()) + exp_offset_s}).encode()
    ).rstrip(b"=")
    sig = hmac.new(secret.encode(), hdr + b"." + pay, hashlib.sha256).digest()
    sig_b64 = base64.urlsafe_b64encode(sig).rstrip(b"=")
    return b".".join((hdr, pay, sig_b64)).decode("ascii")


def send_chunked_upload(
    host: str,
    port: int,
    path: str,
    token: str,
    total_bytes: int,
    chunk_size: int = 8192,
    timeout_s: float = 5.0,
) -> int:
    head = (
        f"POST {path} HTTP/1.1\r\n"
        f"Host: {host}:{port}\r\n"
        f"Authorization: Bearer {token}\r\n"
        f"Transfer-Encoding: chunked\r\n"
        f"Content-Type: application/octet-stream\r\n"
        f"Connection: close\r\n"
        f"\r\n"
    ).encode("ascii")

    # Sanity check: ensure Content-Length is genuinely absent on the wire.
    assert b"content-length" not in head.lower()

    with socket.create_connection((host, port), timeout=timeout_s) as sock:
        sock.settimeout(timeout_s)
        sock.sendall(head)
        sent = 0
        chunk_data = b"A" * chunk_size
        try:
            while sent < total_bytes:
                n = min(chunk_size, total_bytes - sent)
                frame = f"{n:x}\r\n".encode("ascii") + chunk_data[:n] + b"\r\n"
                sock.sendall(frame)
                sent += n
            sock.sendall(b"0\r\n\r\n")
        except (BrokenPipeError, ConnectionResetError, OSError):
            # Server may close early after writing 413.
            pass

        resp = b""
        while True:
            try:
                data = sock.recv(4096)
            except (ConnectionResetError, socket.timeout):
                break
            if not data:
                break
            resp += data
            if b"\r\n" in resp:
                break

    first_line = resp.split(b"\r\n", 1)[0].decode("ascii", errors="replace")
    parts = first_line.split()
    return int(parts[1]) if len(parts) >= 2 and parts[1].isdigit() else 0


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify real Transfer-Encoding: chunked 413 without Content-Length")
    parser.add_argument("--url", default="http://127.0.0.1:8000/api/upload")
    parser.add_argument("--jwt-secret", default="boelen-bench-secret-do-not-use-in-prod")
    parser.add_argument("--bytes", type=int, default=96 * 1024, help="total streamed bytes (> 64 KiB limit)")
    parser.add_argument("--count", type=int, default=10, help="number of chunked attack requests")
    args = parser.parse_args()

    parsed = urllib.parse.urlparse(args.url)
    host = parsed.hostname or "127.0.0.1"
    port = parsed.port or 80
    path = parsed.path or "/api/upload"
    token = make_hs256_jwt(args.jwt_secret)

    statuses: dict[int, int] = {}
    for _ in range(args.count):
        code = send_chunked_upload(host, port, path, token, args.bytes)
        statuses[code] = statuses.get(code, 0) + 1

    ok_413 = statuses.get(413, 0)
    result = {
        "verifier": "s3_chunked_verifier",
        "wire_content_length_present": False,
        "wire_transfer_encoding": "chunked",
        "requests": args.count,
        "bytes_per_request": args.bytes,
        "statuses": statuses,
        "rejected_413": ok_413,
        "pass": ok_413 == args.count,
    }
    print(json.dumps(result, indent=2))
    return 0 if result["pass"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
