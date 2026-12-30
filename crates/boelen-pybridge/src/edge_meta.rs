//! Binary edge-verification metadata passed from `boelen-http` to `@py` over SHM (ADR-02).
//!
//! Verification status is transmitted strictly via [`EdgeRequestMeta`] rather than
//! mutable HTTP headers so external clients cannot spoof edge-verified claims.

use serde::{Deserialize, Serialize};

/// Edge JWT verification outcome (ADR-02).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JwtEdgeStatus {
    #[default]
    NoToken = 0,
    Valid = 1,
    Invalid = 2,
    Expired = 3,
}

impl JwtEdgeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoToken => "none",
            Self::Valid => "valid",
            Self::Invalid => "invalid",
            Self::Expired => "expired",
        }
    }
}

/// Fixed-layout verified JWT metadata embedded inside [`EdgeRequestMeta`].
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EdgeJwtClaims {
    pub status: JwtEdgeStatus,
    pub _reserved: [u8; 3],
    pub exp: i64,
    pub iat: i64,
    pub nbf: i64,
    pub iss_offset: u32,
    pub iss_len: u32,
    pub sub_offset: u32,
    pub sub_len: u32,
    pub claims_json_offset: u32,
    pub claims_json_len: u32,
}

/// Per-request edge metadata struct written into the SHM envelope (ADR-02).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EdgeRequestMeta {
    pub request_id: u64,
    pub deadline_unix_ms: i64,
    pub client_ip_v6: [u8; 16],
    pub jwt: EdgeJwtClaims,
    pub body_len: u64,
}

/// High-level owned representation mapped to `scope["extensions"]["boelen.edge"]` in ASGI.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeExtensionPayload {
    pub request_id: u64,
    pub verified_by_edge: bool,
    pub client_ip: String,
    pub jwt: EdgeJwtExtension,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct EdgeJwtExtension {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iss: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claims_json: Option<String>,
}

/// Encode `iss`, `sub`, and `claims_json` strings into an arena byte buffer and fill offsets.
#[allow(clippy::too_many_arguments)]
pub fn encode_jwt_claims_arena(
    status: JwtEdgeStatus,
    exp: i64,
    iat: i64,
    nbf: i64,
    iss: &str,
    sub: &str,
    claims_json: &str,
    arena: &mut Vec<u8>,
) -> EdgeJwtClaims {
    let iss_offset = arena.len() as u32;
    arena.extend_from_slice(iss.as_bytes());
    let iss_len = iss.len() as u32;

    let sub_offset = arena.len() as u32;
    arena.extend_from_slice(sub.as_bytes());
    let sub_len = sub.len() as u32;

    let claims_json_offset = arena.len() as u32;
    arena.extend_from_slice(claims_json.as_bytes());
    let claims_json_len = claims_json.len() as u32;

    EdgeJwtClaims {
        status,
        _reserved: [0; 3],
        exp,
        iat,
        nbf,
        iss_offset,
        iss_len,
        sub_offset,
        sub_len,
        claims_json_offset,
        claims_json_len,
    }
}

/// Safely decode a UTF-8 slice from an arena buffer.
pub fn decode_arena_str(arena: &[u8], offset: u32, len: u32) -> Option<&str> {
    let start = offset as usize;
    let end = start.checked_add(len as usize)?;
    let slice = arena.get(start..end)?;
    std::str::from_utf8(slice).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_roundtrip_jwt_claims() {
        let mut arena = Vec::new();
        let claims = encode_jwt_claims_arena(
            JwtEdgeStatus::Valid,
            1_900_000_000,
            1_800_000_000,
            1_800_000_000,
            "https://auth.boelen.dev",
            "user-42",
            r#"{"tenant_id":"acme"}"#,
            &mut arena,
        );
        assert_eq!(claims.status, JwtEdgeStatus::Valid);
        assert_eq!(
            decode_arena_str(&arena, claims.iss_offset, claims.iss_len),
            Some("https://auth.boelen.dev")
        );
        assert_eq!(
            decode_arena_str(&arena, claims.sub_offset, claims.sub_len),
            Some("user-42")
        );
        assert_eq!(
            decode_arena_str(&arena, claims.claims_json_offset, claims.claims_json_len),
            Some(r#"{"tenant_id":"acme"}"#)
        );
    }
}
