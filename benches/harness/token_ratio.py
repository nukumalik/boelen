"""Approximate token efficiency ratio check (spec §11.5: <= 1.05x standard Python)."""


def approx_tokens(text: str) -> int:
    return len(text.encode("utf-8")) // 4 + 1


def measure_ratio(boelen_src: str, python_src: str) -> float:
    return approx_tokens(boelen_src) / max(1, approx_tokens(python_src))


if __name__ == "__main__":
    sample = (
        "TAX_RATE = 0.11\n"
        "def calc_total(price: float, qty: int, discount_pct: float) -> float:\n"
        "    subtotal = price * qty\n"
        "    discount = subtotal * (discount_pct / 100.0)\n"
        "    return (subtotal - discount) * (1.0 + TAX_RATE)\n"
    )
    print(f"token_ratio={measure_ratio(sample, sample):.3f}")
