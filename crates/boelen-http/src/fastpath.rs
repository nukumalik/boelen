//! Explicit `@native` read fast-path & SQL View contract (ADR-05).
//!
//! No magic ORM bypass: fast paths must be explicitly declared as either a
//! `@native` handler or a `SqlJsonView` with strict parameter trust boundaries
//! and startup connection-budget validation.

use std::collections::HashMap;

use boelen_pybridge::EdgeExtensionPayload;
use thiserror::Error;

/// Strict binding distinguishing trusted JWT claims from untrusted client inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamBinding {
    /// Taken exclusively from verified `EdgeJwtClaims` (never from query/path params).
    TrustedJwtClaim { column: String, claim_name: String },
    /// Taken from a typed HTTP path parameter.
    PathParam { column: String, name: String },
    /// Taken from an HTTP query parameter (non-security filters only).
    QueryParam { column: String, name: String },
}

/// Source backing an explicit read fast-path route (ADR-05).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FastPathSource {
    NativeHandler {
        symbol: String,
    },
    SqlJsonView {
        /// Must match `[a-zA-Z0-9_.]+`.
        view_name: String,
        bindings: Vec<ParamBinding>,
        max_rows: u32,
        pool_name: String,
    },
}

/// Startup database connection budget guard (ADR-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionBudgetConfig {
    pub db_max_connections: u32,
    pub rust_pool_max: u32,
    pub py_worker_pool_max: u32,
}

/// Explicit read-only (`GET` / `HEAD`) fast-path route specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FastPathRoute {
    pub path: String,
    pub source: FastPathSource,
    pub requires_valid_jwt: bool,
    pub surrogate_key_template: Option<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FastPathError {
    #[error(
        "connection budget exceeded: rust({rust}) + py({py} * {workers}) = {total} > db_max({db_max}); consider PgBouncer"
    )]
    ConnectionBudgetExceeded {
        rust: u32,
        py: u32,
        workers: u32,
        total: u64,
        db_max: u32,
    },
    #[error("invalid SQL identifier `{0}`")]
    InvalidIdentifier(String),
    #[error("security column `{column}` must use ParamBinding::TrustedJwtClaim")]
    UntrustedSecurityBinding { column: String },
    #[error("missing verified JWT claim `{0}`")]
    MissingTrustedClaim(String),
    #[error("fast-path route `{0}` requires a valid edge-verified JWT")]
    Unauthorized(String),
}

/// Columns that must always come from `TrustedJwtClaim` rather than query/path strings.
const SECURITY_COLUMNS: &[&str] = &["tenant_id", "user_id", "org_id", "account_id"];

/// Validate that a SQL identifier contains only `[a-zA-Z0-9_.]` and is non-empty.
pub fn is_valid_sql_identifier(ident: &str) -> bool {
    !ident.is_empty()
        && ident
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
        && !ident.starts_with('.')
        && !ident.ends_with('.')
        && !ident.contains("..")
}

/// Validate `rust_pool_max + (py_worker_pool_max * num_workers) <= db_max_connections`.
pub fn validate_connection_budget(
    cfg: &ConnectionBudgetConfig,
    num_workers: u32,
) -> Result<(), FastPathError> {
    let total = cfg.rust_pool_max as u64 + (cfg.py_worker_pool_max as u64 * num_workers as u64);
    if total > cfg.db_max_connections as u64 {
        return Err(FastPathError::ConnectionBudgetExceeded {
            rust: cfg.rust_pool_max,
            py: cfg.py_worker_pool_max,
            workers: num_workers,
            total,
            db_max: cfg.db_max_connections,
        });
    }
    Ok(())
}

/// Validate a [`FastPathRoute`] at startup (fail-fast).
pub fn validate_fast_path_route(route: &FastPathRoute) -> Result<(), FastPathError> {
    if let FastPathSource::SqlJsonView {
        view_name,
        bindings,
        ..
    } = &route.source
    {
        if !is_valid_sql_identifier(view_name) {
            return Err(FastPathError::InvalidIdentifier(view_name.clone()));
        }
        for binding in bindings {
            match binding {
                ParamBinding::TrustedJwtClaim { column, claim_name } => {
                    if !is_valid_sql_identifier(column) {
                        return Err(FastPathError::InvalidIdentifier(column.clone()));
                    }
                    if !is_valid_sql_identifier(claim_name) {
                        return Err(FastPathError::InvalidIdentifier(claim_name.clone()));
                    }
                }
                ParamBinding::PathParam { column, .. }
                | ParamBinding::QueryParam { column, .. } => {
                    if !is_valid_sql_identifier(column) {
                        return Err(FastPathError::InvalidIdentifier(column.clone()));
                    }
                    if SECURITY_COLUMNS.contains(&column.to_ascii_lowercase().as_str()) {
                        return Err(FastPathError::UntrustedSecurityBinding {
                            column: column.clone(),
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

/// Resolve bound SQL parameters strictly honoring trust boundaries.
/// Query/path parameters with names matching a `TrustedJwtClaim` are ignored.
pub fn resolve_bindings(
    route: &FastPathRoute,
    edge: &EdgeExtensionPayload,
    path_params: &HashMap<String, String>,
    query_params: &HashMap<String, String>,
) -> Result<Vec<(String, String)>, FastPathError> {
    if route.requires_valid_jwt && !edge.verified_by_edge {
        return Err(FastPathError::Unauthorized(route.path.clone()));
    }
    let FastPathSource::SqlJsonView { bindings, .. } = &route.source else {
        return Ok(Vec::new());
    };

    let claims_json: Option<serde_json::Value> = edge
        .jwt
        .claims_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok());

    let mut out = Vec::with_capacity(bindings.len());
    for b in bindings {
        match b {
            ParamBinding::TrustedJwtClaim { column, claim_name } => {
                if !edge.verified_by_edge {
                    return Err(FastPathError::Unauthorized(route.path.clone()));
                }
                let val = if claim_name == "sub" {
                    edge.jwt.sub.clone()
                } else {
                    claims_json.as_ref().and_then(|v| {
                        v.get(claim_name).map(|c| match c {
                            serde_json::Value::String(s) => s.clone(),
                            other => other.to_string(),
                        })
                    })
                };
                let Some(v) = val else {
                    return Err(FastPathError::MissingTrustedClaim(claim_name.clone()));
                };
                out.push((column.clone(), v));
            }
            ParamBinding::PathParam { column, name } => {
                if let Some(v) = path_params.get(name) {
                    out.push((column.clone(), v.clone()));
                }
            }
            ParamBinding::QueryParam { column, name } => {
                if let Some(v) = query_params.get(name) {
                    out.push((column.clone(), v.clone()));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_pybridge::EdgeJwtExtension;

    #[test]
    fn connection_budget_enforced() {
        let cfg = ConnectionBudgetConfig {
            db_max_connections: 100,
            rust_pool_max: 20,
            py_worker_pool_max: 15,
        };
        assert!(validate_connection_budget(&cfg, 4).is_ok()); // 20 + 60 = 80 <= 100
        assert!(matches!(
            validate_connection_budget(&cfg, 6),
            Err(FastPathError::ConnectionBudgetExceeded { .. })
        ));
    }

    #[test]
    fn rejects_untrusted_tenant_binding_and_invalid_identifier() {
        let bad_binding = FastPathRoute {
            path: "/orders".into(),
            source: FastPathSource::SqlJsonView {
                view_name: "public.orders_json_v".into(),
                bindings: vec![ParamBinding::QueryParam {
                    column: "tenant_id".into(),
                    name: "tenant_id".into(),
                }],
                max_rows: 100,
                pool_name: "default".into(),
            },
            requires_valid_jwt: true,
            surrogate_key_template: None,
        };
        assert!(matches!(
            validate_fast_path_route(&bad_binding),
            Err(FastPathError::UntrustedSecurityBinding { .. })
        ));

        let bad_ident = FastPathRoute {
            path: "/orders".into(),
            source: FastPathSource::SqlJsonView {
                view_name: "orders; DROP TABLE users;--".into(),
                bindings: vec![],
                max_rows: 100,
                pool_name: "default".into(),
            },
            requires_valid_jwt: false,
            surrogate_key_template: None,
        };
        assert!(matches!(
            validate_fast_path_route(&bad_ident),
            Err(FastPathError::InvalidIdentifier(_))
        ));
    }

    #[test]
    fn trusted_jwt_claim_ignores_spoofed_query_param() {
        let route = FastPathRoute {
            path: "/orders".into(),
            source: FastPathSource::SqlJsonView {
                view_name: "public.orders_json_v".into(),
                bindings: vec![
                    ParamBinding::TrustedJwtClaim {
                        column: "tenant_id".into(),
                        claim_name: "tenant_id".into(),
                    },
                    ParamBinding::QueryParam {
                        column: "status".into(),
                        name: "status".into(),
                    },
                ],
                max_rows: 50,
                pool_name: "default".into(),
            },
            requires_valid_jwt: true,
            surrogate_key_template: None,
        };
        assert!(validate_fast_path_route(&route).is_ok());

        let edge = EdgeExtensionPayload {
            request_id: 1,
            verified_by_edge: true,
            client_ip: "127.0.0.1".into(),
            jwt: EdgeJwtExtension {
                status: "valid".into(),
                iss: Some("https://boelen.dev".into()),
                sub: Some("user-1".into()),
                exp: Some(9_999_999_999),
                claims_json: Some(r#"{"tenant_id":"acme"}"#.into()),
            },
        };
        let mut query = HashMap::new();
        query.insert("tenant_id".into(), "victim".into());
        query.insert("status".into(), "open".into());

        let resolved = resolve_bindings(&route, &edge, &HashMap::new(), &query).unwrap();
        assert_eq!(
            resolved,
            vec![
                ("tenant_id".into(), "acme".into()),
                ("status".into(), "open".into()),
            ]
        );
    }
}
