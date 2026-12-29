use std::sync::Arc;
use std::time::Instant;

use boelen_http::HotSwapSlot;

#[test]
fn hotswap_zero_drop() {
    let slot = Arc::new(HotSwapSlot::new("v1"));
    let in_flight = slot.load();
    let start = Instant::now();
    let v2 = slot.swap("v2");
    let elapsed_ms = start.elapsed().as_millis();

    assert_eq!(v2, 2);
    assert!(elapsed_ms < 100);
    assert_eq!(in_flight.handler, "v1");
    assert_eq!(slot.load().handler, "v2");
}
