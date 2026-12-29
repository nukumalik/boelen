"""Arrow/DLPack-compatible binary SHM frame codec for Boelen @py workers (F3-03)."""

import struct

ARROW_FRAME_MAGIC = b"BLNA"
DESC_SIZE = 64
FRAME_HDR_SIZE = 16
TOTAL_HDR_SIZE = DESC_SIZE + FRAME_HDR_SIZE
MAX_FRAME_SIZE = 64 * 1024 * 1024


def encode_frame(payload: bytes, fmt: int = 1, item_count: int = 1) -> bytes:
    """Encode payload with a 64B descriptor placeholder + 16B frame header."""
    if len(payload) > MAX_FRAME_SIZE:
        raise ValueError(f"frame payload too large: {len(payload)} > {MAX_FRAME_SIZE}")
    desc = bytearray(DESC_SIZE)
    struct.pack_into("<Q", desc, 0, 0x424C4E3100000001)  # BLN1 | QUEUED
    struct.pack_into("<Q", desc, 32, TOTAL_HDR_SIZE)
    struct.pack_into("<Q", desc, 40, len(payload))
    hdr = struct.pack("<4sB3xII", ARROW_FRAME_MAGIC, fmt, item_count, len(payload))
    return bytes(desc) + hdr + payload


def decode_frame(buf: bytes) -> tuple[int, int, bytes]:
    """Decode `(fmt, item_count, payload)` from an SHM buffer with strict bounds checks."""
    if len(buf) < TOTAL_HDR_SIZE:
        raise ValueError(f"buffer too small for frame header: {len(buf)} < {TOTAL_HDR_SIZE}")
    magic, fmt, item_count, length = struct.unpack_from("<4sB3xII", buf, DESC_SIZE)
    if magic != ARROW_FRAME_MAGIC:
        raise ValueError(f"invalid frame magic: {magic!r}")
    if fmt not in (0, 1, 2):
        raise ValueError(f"unknown frame format byte: {fmt}")
    if length > MAX_FRAME_SIZE or TOTAL_HDR_SIZE + length > len(buf):
        raise ValueError(f"frame payload out of bounds: {length} (buf={len(buf)})")
    start = TOTAL_HDR_SIZE
    return fmt, item_count, bytes(buf[start : start + length])
