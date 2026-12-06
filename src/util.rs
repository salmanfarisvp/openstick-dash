//! Small shared helpers: running commands, API errors.

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use std::time::Duration;

/// Run a command and return its stdout. Fails with stderr (or stdout) when it exits non-zero.
pub async fn run(cmd: &str, args: &[&str]) -> anyhow::Result<String> {
    run_timeout(cmd, args, Duration::from_secs(60)).await
}

pub async fn run_timeout(cmd: &str, args: &[&str], limit: Duration) -> anyhow::Result<String> {
    let child = tokio::process::Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C")
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(limit, child)
        .await
        .map_err(|_| anyhow::anyhow!("{cmd} timed out"))??;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = if err.trim().is_empty() { String::from_utf8_lossy(&out.stdout) } else { err };
        anyhow::bail!("{}", clean_error(&err));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// First meaningful line of a tool's error output, without "Error:" prefixes.
pub fn clean_error(s: &str) -> String {
    let line = s
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("failed");
    line.trim_start_matches("Error:").trim_start_matches("error:").trim().to_string()
}

/// Split one line of `nmcli -t` output, honouring its `\:` escapes.
pub fn split_terse(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.last_mut().unwrap().push(n);
                }
            }
            ':' => out.push(String::new()),
            _ => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// Random hex token from the kernel's CSPRNG.
pub fn token(bytes: usize) -> String {
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .expect("read /dev/urandom");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Error returned by API handlers: JSON `{ "error": "..." }` with a status code.
pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn bad(msg: impl Into<String>) -> Self {
        Self(StatusCode::BAD_REQUEST, msg.into())
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self(StatusCode::NOT_FOUND, msg.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for ApiError {
    fn from(e: E) -> Self {
        let e: anyhow::Error = e.into();
        Self(StatusCode::INTERNAL_SERVER_ERROR, clean_error(&format!("{e:#}")))
    }
}

pub type ApiResult<T> = Result<Json<T>, ApiError>;

pub fn ok() -> ApiResult<serde_json::Value> {
    Ok(Json(serde_json::json!({ "ok": true })))
}
