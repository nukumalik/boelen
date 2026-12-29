#!/usr/bin/env python3
"""Persistent Boelen @py sidecar worker speaking 64B descriptor SHM frames (F3-03)."""

import argparse
import signal
import struct
import time
from multiprocessing import shared_memory

from shm_codec import decode_frame, encode_frame

MAIL_MAGIC_BLN1 = 0x424C4E31
STATE_QUEUED = 1
STATE_DONE = 3


def _handle_one(shm: shared_memory.SharedMemory) -> bool:
    seq = struct.unpack_from("<I", shm.buf, 4)[0]
    state = struct.unpack_from("<I", shm.buf, 0)[0]
    if (seq & 1) != 0 or state != STATE_QUEUED:
        return False
    fmt, item_count, payload = decode_frame(shm.buf)
    reply = encode_frame(payload, fmt=fmt, item_count=item_count)
    if len(reply) > shm.size:
        raise ValueError(f"reply frame ({len(reply)} B) exceeds SHM size ({shm.size} B)")
    shm.buf[: len(reply)] = reply
    struct.pack_into("<I", shm.buf, 0, STATE_DONE)
    return True


def run_worker(shm_name: str, once: bool = False) -> None:
    running = True

    def _stop(_sig, _frame):
        nonlocal running
        running = False

    signal.signal(signal.SIGTERM, _stop)
    signal.signal(signal.SIGINT, _stop)

    shm = shared_memory.SharedMemory(name=shm_name)
    try:
        while running:
            handled = _handle_one(shm)
            if once and handled:
                break
            if not handled:
                time.sleep(0.001)
    finally:
        shm.close()


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--shm", required=True)
    parser.add_argument("--once", action="store_true", help="exit after handling one frame")
    args = parser.parse_args()
    run_worker(args.shm, once=args.once)


if __name__ == "__main__":
    main()
