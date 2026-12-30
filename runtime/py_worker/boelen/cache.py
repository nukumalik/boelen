"""Boelen HTTP `Surrogate-Key` post-commit cache invalidation helpers (ADR-03).

Usage — Django (`transaction.on_commit`):
    from django.db import transaction
    from boelen.cache import invalidate_keys_sync

    def update_order(order_id: int, product_id: int, data: dict):
        with transaction.atomic():
            Order.objects.filter(id=order_id).update(**data)
            transaction.on_commit(
                lambda: invalidate_keys_sync([f"order:{order_id}", f"product:{product_id}"])
            )

Usage — FastAPI (explicit post-commit; avoid LIFO teardown dependencies):
    @app.put("/orders/{order_id}")
    async def update_order(order_id: int, payload: OrderUpdate, db=Depends(get_db)):
        order = await apply_order_update(db, order_id, payload)
        await db.commit()
        await invalidate_keys([f"order:{order_id}", f"product:{order.product_id}"])
        return order

Usage — SQLAlchemy (`after_commit` event listener):
    from sqlalchemy import event
    from sqlalchemy.orm import Session

    @event.listens_for(Session, "after_commit")
    def on_after_commit(session):
        keys = session.info.pop("boelen_invalidate_keys", None)
        if keys:
            invalidate_keys_sync(keys)
"""

from __future__ import annotations

from collections.abc import Callable, Sequence
import threading

MAX_SURROGATE_KEYS_PER_EVENT = 32
MAX_SURROGATE_KEY_LEN = 64

_handler_lock = threading.Lock()
_invalidation_handler: Callable[[list[str]], None] | None = None
_pending_buffer: list[list[str]] = []


def _sanitize_keys(keys: Sequence[str]) -> list[str]:
    clean: list[str] = []
    for k in keys:
        if isinstance(k, str) and 0 < len(k) <= MAX_SURROGATE_KEY_LEN:
            clean.append(k)
        if len(clean) >= MAX_SURROGATE_KEYS_PER_EVENT:
            break
    return clean


def set_invalidation_handler(handler: Callable[[list[str]], None] | None) -> None:
    """Register the transport hook (e.g. SHM invalidation ring writer) used by Boelen."""
    global _invalidation_handler
    with _handler_lock:
        _invalidation_handler = handler


def drain_buffered_invalidations() -> list[list[str]]:
    """Drain invalidations queued when no transport handler was attached."""
    with _handler_lock:
        out = list(_pending_buffer)
        _pending_buffer.clear()
        return out


def invalidate_keys_sync(keys: Sequence[str]) -> list[str]:
    """Synchronously publish post-commit `Surrogate-Key` invalidation events."""
    clean = _sanitize_keys(keys)
    if not clean:
        return []
    with _handler_lock:
        handler = _invalidation_handler
        if handler is None:
            _pending_buffer.append(clean)
            return clean
    handler(clean)
    return clean


async def invalidate_keys(keys: Sequence[str]) -> list[str]:
    """Async wrapper for post-commit `Surrogate-Key` invalidation."""
    return invalidate_keys_sync(keys)
