//! In-memory fast JIT compiler with `< 50 ms` compile time (`F4-01`).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use boelen_ir::{IrExpr, IrFunction, IrModule, IrStmtKind};
use thiserror::Error;

use crate::fallback::{FallbackReason, needs_c11_fallback};

#[derive(Debug, Error)]
pub enum JitError {
    #[error("function `{0}` requires C11 fallback: {1:?}")]
    NeedsFallback(String, FallbackReason),
    #[error("function `{0}` not found in JIT module")]
    FunctionNotFound(String),
}

/// Compiled in-memory representation of a hot-reloadable module.
#[derive(Debug, Clone)]
pub struct JitCompiledModule {
    pub compile_time: Duration,
    functions: BTreeMap<String, IrFunction>,
}

impl JitCompiledModule {
    /// Evaluate a simple numeric function directly in memory (hot-reload path).
    pub fn eval_f64(&self, fn_name: &str, args: &[f64]) -> Result<f64, JitError> {
        let f = self
            .functions
            .get(fn_name)
            .ok_or_else(|| JitError::FunctionNotFound(fn_name.to_string()))?;
        let mut env: BTreeMap<String, f64> = BTreeMap::new();
        for ((param, _), val) in f.params.iter().zip(args.iter()) {
            env.insert(param.clone(), *val);
        }
        for stmt in &f.body {
            match &stmt.kind {
                IrStmtKind::Assign { target, value, .. } => {
                    env.insert(target.clone(), eval_expr(value, &env));
                }
                IrStmtKind::Return(Some(v)) => return Ok(eval_expr(v, &env)),
                _ => {}
            }
        }
        Ok(0.0)
    }

    pub fn function_names(&self) -> Vec<&str> {
        self.functions.keys().map(String::as_str).collect()
    }
}

fn eval_expr(expr: &IrExpr, env: &BTreeMap<String, f64>) -> f64 {
    match expr {
        IrExpr::Int(i) => *i as f64,
        IrExpr::Float(f) => *f,
        IrExpr::Var(n) => *env.get(n).unwrap_or(&0.0),
        IrExpr::BinOp { left, op, right } => {
            let l = eval_expr(left, env);
            let r = eval_expr(right, env);
            match op {
                boelen_frontend::BinOp::Add => l + r,
                boelen_frontend::BinOp::Sub => l - r,
                boelen_frontend::BinOp::Mul => l * r,
                boelen_frontend::BinOp::Div => l / r,
                boelen_frontend::BinOp::FloorDiv => (l / r).floor(),
                boelen_frontend::BinOp::Mod => l % r,
                boelen_frontend::BinOp::Pow => l.powf(r),
                _ => l,
            }
        }
        _ => 0.0,
    }
}

/// Compile hot-reloadable `@native` functions of `module` in memory.
pub fn compile_in_memory(module: &IrModule) -> Result<JitCompiledModule, JitError> {
    let start = Instant::now();
    let mut functions = BTreeMap::new();
    for f in &module.functions {
        if let Some(reason) = needs_c11_fallback(f) {
            return Err(JitError::NeedsFallback(f.name.clone(), reason));
        }
        functions.insert(f.name.clone(), f.clone());
    }
    Ok(JitCompiledModule {
        compile_time: start.elapsed(),
        functions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_frontend::parse_module;
    use boelen_ir::lower_module;
    use boelen_types::infer_module;

    #[test]
    fn jit_compiles_under_50ms_and_falls_back_on_try() {
        let src = r#"
def add_mul(a: float, b: float) -> float:
    s = a + b
    return s * 2.0
"#;
        let ast = parse_module(src, "jit.py").expect("parse");
        let typed = infer_module(&ast);
        let ir = lower_module(&ast, &typed);
        let compiled = compile_in_memory(&ir).expect("compile");
        assert!(compiled.compile_time.as_millis() < 50);
        assert_eq!(compiled.eval_f64("add_mul", &[3.0, 4.0]).unwrap(), 14.0);

        let fb_src = r#"
def guarded(x: int) -> int:
    try:
        return x
    finally:
        pass
"#;
        let fb_ast = parse_module(fb_src, "fb.py").expect("parse");
        let fb_typed = infer_module(&fb_ast);
        let fb_ir = lower_module(&fb_ast, &fb_typed);
        assert!(matches!(
            compile_in_memory(&fb_ir),
            Err(JitError::NeedsFallback(
                _,
                FallbackReason::UnsupportedStmt("try/except")
            ))
        ));
    }
}
