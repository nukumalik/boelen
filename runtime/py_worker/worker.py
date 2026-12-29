#!/usr/bin/env python3
"""Minimal Boelen @py sidecar worker speaking 64B descriptor SHM frames (F3-03)."""

import argparse
from multiprocessing import shared_memory

from shm_codec import decode_frame, encode_frame


def run_once(shm_name: str) -> None:
    shm = shared_memory.SharedMemory(name=shm_name)
    try:
        fmt, item_count, payload = decode_frame(shm.buf)
        reply = encode_frame(payload, fmt=fmt, item_count=item_count)
        shm.buf[: len(reply)] = reply
    finally:
        shm.close()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--shm", required=True)
    args = parser.parse_args()
    run_once(args.shm)


if __name__ == "__main__":
    main()
