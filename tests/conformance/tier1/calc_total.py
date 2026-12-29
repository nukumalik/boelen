TAX_RATE = 0.11

def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)

print(calc_total(100.0, 2, 10.0))
print(f"qty={3}")
