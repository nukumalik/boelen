//! `BoelenVal`: 16-byte tagged value fallback for mixed/dynamic boundaries (`F2-02`).

use static_assertions::const_assert_eq;

/// Compact 16-byte tagged enum representing any lightweight Boelen value.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoelenVal {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    /// Interned or arena-referenced string/object handle (`offset` or ID).
    Handle(u64),
}

// Enforce exact 16-byte ABI layout at compile time.
const_assert_eq!(std::mem::size_of::<BoelenVal>(), 16);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boelen_val_is_16_bytes() {
        assert_eq!(std::mem::size_of::<BoelenVal>(), 16);
        let v = BoelenVal::Int(42);
        assert_eq!(v, BoelenVal::Int(42));
        let f = BoelenVal::Float(199.8);
        assert_eq!(f, BoelenVal::Float(199.8));
    }
}
