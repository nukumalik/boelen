//! Uvicorn-free ASGI 3.0 & WSGI bridge protocol over JSON-lines stdio (`F2-05`).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Protocol variant spoken by the Python worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BridgeMode {
    Asgi,
    Wsgi,
}

/// Request envelope sent from Rust router to `runtime/py_worker/asgi_host.py`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpRequestSpec {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: String,
}

/// Response envelope returned from `runtime/py_worker/asgi_host.py`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpResponseSpec {
    pub status: u16,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: String,
}

#[derive(Debug, Error)]
pub enum AsgiError {
    #[error("failed to spawn python worker: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("worker closed unexpectedly")]
    WorkerClosed,
}

/// Managed subprocess hosting a Python ASGI 3.0 or WSGI callable.
pub struct AsgiBridge {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl AsgiBridge {
    /// Launch `script_path` with `mode` (`asgi` or `wsgi`) and target `app_target` (e.g. `builtin:demo`).
    pub fn spawn(
        python_bin: &str,
        script_path: &Path,
        mode: BridgeMode,
        app_target: &str,
    ) -> Result<Self, AsgiError> {
        let mode_str = match mode {
            BridgeMode::Asgi => "asgi",
            BridgeMode::Wsgi => "wsgi",
        };
        let mut child = Command::new(python_bin)
            .arg(script_path)
            .arg("--mode")
            .arg(mode_str)
            .arg("--app")
            .arg(app_target)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;

        let stdin = child.stdin.take().ok_or(AsgiError::WorkerClosed)?;
        let stdout = BufReader::new(child.stdout.take().ok_or(AsgiError::WorkerClosed)?);
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    /// Dispatch one HTTP request to the Python ASGI/WSGI worker.
    pub fn handle(&mut self, req: &HttpRequestSpec) -> Result<HttpResponseSpec, AsgiError> {
        let line = serde_json::to_string(req)?;
        writeln!(self.stdin, "{line}")?;
        self.stdin.flush()?;

        let mut resp_line = String::new();
        let n = self.stdout.read_line(&mut resp_line)?;
        if n == 0 {
            return Err(AsgiError::WorkerClosed);
        }
        Ok(serde_json::from_str(&resp_line)?)
    }
}

impl Drop for AsgiBridge {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn python_bin() -> &'static str {
        for bin in ["python3", "python"] {
            if let Ok(s) = Command::new(bin)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                && s.success()
            {
                return bin;
            }
        }
        panic!("python not found");
    }

    fn host_script() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("runtime")
            .join("py_worker")
            .join("asgi_host.py")
    }

    #[test]
    fn asgi_bridge() {
        let py = python_bin();
        let script = host_script();

        // Test ASGI 3.0 mode (GET with query + POST JSON).
        let mut asgi =
            AsgiBridge::spawn(py, &script, BridgeMode::Asgi, "builtin:demo").expect("spawn asgi");
        let get_resp = asgi
            .handle(&HttpRequestSpec {
                method: "GET".to_string(),
                path: "/echo".to_string(),
                query: "name=boelen".to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            })
            .expect("asgi GET");
        assert_eq!(get_resp.status, 200);
        assert!(get_resp.body.contains("boelen"));

        let post_resp = asgi
            .handle(&HttpRequestSpec {
                method: "POST".to_string(),
                path: "/echo".to_string(),
                query: String::new(),
                headers: BTreeMap::from([(
                    "content-type".to_string(),
                    "application/json".to_string(),
                )]),
                body: r#"{"hello":"asgi"}"#.to_string(),
            })
            .expect("asgi POST");
        assert_eq!(post_resp.status, 200);
        assert!(post_resp.body.contains("asgi"));

        // Test WSGI mode.
        let mut wsgi =
            AsgiBridge::spawn(py, &script, BridgeMode::Wsgi, "builtin:demo").expect("spawn wsgi");
        let wsgi_resp = wsgi
            .handle(&HttpRequestSpec {
                method: "GET".to_string(),
                path: "/wsgi-test".to_string(),
                query: "k=v".to_string(),
                headers: BTreeMap::new(),
                body: String::new(),
            })
            .expect("wsgi GET");
        assert_eq!(wsgi_resp.status, 200);
        assert!(wsgi_resp.body.contains("/wsgi-test"));
        assert!(wsgi_resp.body.contains("k=v"));
    }
}
