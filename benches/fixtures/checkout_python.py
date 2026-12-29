from fastapi import FastAPI
from pydantic import BaseModel

TAX_RATE: float = 0.11
DEFAULT_CURRENCY: str = "IDR"

app = FastAPI()


class CheckoutRequest(BaseModel):
    price: float
    qty: int
    discount_pct: float


class CheckoutResponse(BaseModel):
    total: float
    currency: str
    qty: int


def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)


@app.post("/checkout", response_model=CheckoutResponse)
def checkout(req: CheckoutRequest) -> CheckoutResponse:
    total = calc_total(req.price, req.qty, req.discount_pct)
    return CheckoutResponse(
        total=total,
        currency=DEFAULT_CURRENCY,
        qty=req.qty,
    )


@app.get("/health")
def health() -> str:
    return "ok"
