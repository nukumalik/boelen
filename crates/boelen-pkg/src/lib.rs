//! Boelen package manager: `uv` resolver, `~/.boelen/store/` hardlink store,
//! Smart Native Substitution, `.pyi` Auto-Shim generator, and Split-Cell shaker (Phases 3 & 4).

pub mod shaker;
pub mod store;
pub mod stub_gen;
pub mod substitution;
pub mod uv;

pub use shaker::{needs_split_cell, shake_py_deps};
pub use store::{GlobalStore, fnv1a_hex};
pub use stub_gen::generate_stub;
pub use substitution::{NativeSub, lookup_native_substitution};
pub use uv::{UvError, uv_install};
