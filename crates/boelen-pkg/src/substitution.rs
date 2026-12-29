//! Smart Native Substitution registry (`F3-07`).

/// Native Rust substitute mapping for a well-known Python package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeSub {
    pub py_package: &'static str,
    pub rust_crate: &'static str,
    pub version: &'static str,
}

const REGISTRY: &[NativeSub] = &[
    NativeSub {
        py_package: "ujson",
        rust_crate: "serde_json",
        version: "1.0",
    },
    NativeSub {
        py_package: "orjson",
        rust_crate: "serde_json",
        version: "1.0",
    },
    NativeSub {
        py_package: "tomli",
        rust_crate: "toml",
        version: "0.8",
    },
];

/// Look up an API-compatible native Rust substitute for `package`.
pub fn lookup_native_substitution(package: &str) -> Option<NativeSub> {
    let lower = package.to_ascii_lowercase();
    REGISTRY.iter().copied().find(|s| s.py_package == lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_native_sub_for_json_and_toml() {
        assert_eq!(
            lookup_native_substitution("orjson").map(|s| s.rust_crate),
            Some("serde_json")
        );
        assert_eq!(lookup_native_substitution("pandas"), None);
    }
}
