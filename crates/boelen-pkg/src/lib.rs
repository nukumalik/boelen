//! Boelen package manager: `uv` resolver, `~/.boelen/store/` hardlink store,
//! Smart Native Substitution, and `.pyi` Auto-Shim generator (Phase 3, `F3-07`).

pub mod store;
pub mod stub_gen;
pub mod substitution;
pub mod uv;

pub use store::{GlobalStore, fnv1a_hex};
pub use stub_gen::generate_stub;
pub use substitution::{NativeSub, lookup_native_substitution};
pub use uv::{UvError, uv_install};
