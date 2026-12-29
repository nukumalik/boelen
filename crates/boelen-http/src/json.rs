//! Auto-struct JSON payloads matching spec §6 (`checkout` endpoint).

use serde::{Deserialize, Serialize};

/// Default tax rate constant (matches spec §6 `TAX_RATE = 0.11`).
pub const TAX_RATE: f64 = 0.11;

/// Request body for `POST /checkout`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CheckoutRequest {
    pub price: f64,
    pub qty: i64,
    pub discount_pct: f64,
}

/// Auto-struct response for `POST /checkout` (`#[repr(C)]` layout).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CheckoutResponse {
    pub total: f64,
}

/// Native `calc_total` matching spec §6.
pub fn calc_total(price: f64, qty: i64, discount_pct: f64) -> f64 {
    let subtotal = price * (qty as f64);
    let discount = subtotal * (discount_pct / 100.0);
    (subtotal - discount) * (1.0 + TAX_RATE)
}
