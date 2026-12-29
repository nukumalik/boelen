TAX_RATE = 0.11
DEFAULT_CURRENCY = "IDR"


def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)


@app.post("/checkout")
def checkout(req: dict) -> dict:
    total = calc_total(req["price"], req["qty"], req["discount_pct"])
    return {
        "total": total,
        "currency": DEFAULT_CURRENCY,
        "qty": req["qty"],
    }


@app.get("/health")
def health() -> str:
    return "ok"
