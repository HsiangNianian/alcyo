//! Pre-flight subprocess probe for desktop GPU acceleration modes (#445).
//!
//! Spawns `llama-server` on an ephemeral loopback port with the target mode's flags, waits for
//! `/health` to return HTTP 200, sends a tiny `/v1/chat/completions` request so the backend actually
//! runs inference, and always kills and reaps the child process on every exit path.
//!
//! Settings are mutated only via [`apply_after_probe`] after the probe succeeds.

use crate::metal::{self, Tail};
use crate::settings::Settings;
use serde_json::{json, Value};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Hardware acceleration mode for the desktop `llama-server`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AccelMode {
    Auto,
    Gpu,
    GpuNoBf16,
    Cpu,
}

impl AccelMode {
    /// Stable identifier stored in `remote.json` (`gpuAccel`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Gpu => "gpu",
            Self::GpuNoBf16 => "gpu_no_bf16",
            Self::Cpu => "cpu",
        }
    }

    /// Parse a saved mode string, defaulting unknown values to [`Self::Auto`].
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gpu" => Self::Gpu,
            "gpu_no_bf16" => Self::GpuNoBf16,
            "cpu" => Self::Cpu,
            _ => Self::Auto,
        }
    }

    /// Modes offered on the current desktop platform.
    pub fn desktop_modes() -> &'static [AccelMode] {
        #[cfg(target_os = "macos")]
        {
            &[Self::Auto, Self::Gpu, Self::GpuNoBf16, Self::Cpu]
        }
        #[cfg(not(target_os = "macos"))]
        {
            &[Self::Auto, Self::Gpu, Self::Cpu]
        }
    }
}

impl fmt::Display for AccelMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Parameters for a single pre-flight acceleration probe.
#[derive(Clone, Debug)]
pub struct ProbeConfig {
    pub binary: PathBuf,
    pub model: PathBuf,
    pub mode: AccelMode,
    pub device: Option<String>,
    pub timeout: Duration,
}

/// Cooperative cancellation handle shared between the UI and the probe thread.
#[derive(Clone, Default)]
pub struct ProbeCancel(Arc<AtomicBool>);

impl ProbeCancel {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Successful probe outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeReport {
    pub mode: AccelMode,
    pub elapsed_ms: u64,
}

/// Reasons a pre-flight probe did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeError {
    Cancelled,
    MissingBinary,
    MissingModel,
    TimedOut,
    Failed(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::MissingBinary => f.write_str("llama-server binary not found"),
            Self::MissingModel => f.write_str("local model file not found"),
            Self::TimedOut => f.write_str("probe timed out"),
            Self::Failed(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for ProbeError {}

/// Ensures a spawned probe child is always killed and reaped on every exit path.
struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn new(child: Child) -> Self {
        Self(Some(child))
    }

    fn try_wait(&mut self) -> std::io::Result<Option<std::process::ExitStatus>> {
        match self.0.as_mut() {
            Some(child) => child.try_wait(),
            None => Ok(None),
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Build the `llama-server` command for probing `cfg.mode` on `port`.
fn build_probe_command(cfg: &ProbeConfig, port: u16) -> Command {
    let mut cmd = Command::new(&cfg.binary);
    if let Some(dir) = cfg.binary.parent().filter(|p| !p.as_os_str().is_empty()) {
        #[cfg(target_os = "macos")]
        cmd.env("DYLD_LIBRARY_PATH", dir);
        #[cfg(not(any(target_os = "macos", windows)))]
        cmd.env("LD_LIBRARY_PATH", dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }

    let device = cfg.device.as_deref().map(str::trim).filter(|d| !d.is_empty());
    cmd.arg("-m")
        .arg(&cfg.model)
        .args(["--host", "127.0.0.1", "--port", &port.to_string(), "-c", "512", "-np", "1"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    match cfg.mode {
        AccelMode::Cpu => {
            cmd.args(["--device", "none", "-ngl", "0"]);
        }
        AccelMode::Gpu => {
            if let Some(dev) = device {
                cmd.args(["--device", dev]);
            }
            cmd.args(["-ngl", "auto", "--fit", "on", "-fa", "on"]);
        }
        AccelMode::GpuNoBf16 => {
            if let Some(dev) = device {
                cmd.args(["--device", dev]);
            }
            cmd.args(["-ngl", "auto", "--fit", "on", "-fa", "on"]);
            cmd.env(metal::BF16_OFF, "1");
        }
        AccelMode::Auto => {
            if let Some(dev) = device {
                cmd.args(["--device", dev]);
            }
            cmd.args(["-ngl", "auto", "--fit", "on", "-fa", "auto"]);
        }
    }

    cmd
}

/// Extract the most informative error line from captured stderr output, falling back to `fallback`.
fn informative_error(log: &str, fallback: &str) -> String {
    const INDICATORS: [&str; 12] = [
        "error",
        "failed",
        "fatal",
        "mtllibraryerrordomain",
        "cudaerror",
        "vk::",
        "out of memory",
        "invalid",
        "cannot",
        "unable",
        "panic",
        "abort",
    ];
    let lines: Vec<&str> = log.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if let Some(line) = lines.iter().rev().find(|l| {
        let lower = l.to_ascii_lowercase();
        INDICATORS.iter().any(|needle| lower.contains(needle))
    }) {
        return (*line).to_string();
    }
    lines.last().map(|l| (*l).to_string()).unwrap_or_else(|| fallback.to_string())
}

fn finish_failure(guard: &mut ChildGuard, tail: Option<Tail>, fallback: &str) -> ProbeError {
    guard.stop();
    let log = tail.map(|t| t.finished(Duration::from_secs(2))).unwrap_or_default();
    ProbeError::Failed(informative_error(&log, fallback))
}

fn loopback_agent() -> ureq::Agent {
    ureq::AgentBuilder::new().try_proxy_from_env(false).build()
}

/// Probe `cfg.mode` by spawning `cfg.binary` on a free loopback port, waiting for `/health` == 200,
/// and running a minimal `/v1/chat/completions` request.
pub fn probe_acceleration(cfg: &ProbeConfig, cancel: &ProbeCancel) -> Result<ProbeReport, ProbeError> {
    if cancel.is_cancelled() {
        return Err(ProbeError::Cancelled);
    }
    if !is_existing_file(&cfg.binary) {
        return Err(ProbeError::MissingBinary);
    }
    if !is_existing_file(&cfg.model) {
        return Err(ProbeError::MissingModel);
    }

    let port = crate::free_port().map_err(|e| ProbeError::Failed(format!("failed to bind ephemeral port: {e}")))?;
    let started = Instant::now();
    let cmd = build_probe_command(cfg, port);
    let mut child = crate::spawn_tied(cmd).map_err(|e| ProbeError::Failed(format!("failed to spawn {}: {e}", cfg.binary.display())))?;
    let mut tail = child.stderr.take().map(Tail::follow);
    let mut guard = ChildGuard::new(child);

    let agent = loopback_agent();
    let health_url = format!("http://127.0.0.1:{port}/health");
    let chat_url = format!("http://127.0.0.1:{port}/v1/chat/completions");

    // 1. Poll /health until HTTP 200.
    loop {
        if cancel.is_cancelled() {
            return Err(ProbeError::Cancelled);
        }
        if started.elapsed() >= cfg.timeout {
            return Err(ProbeError::TimedOut);
        }
        if let Ok(Some(status)) = guard.try_wait() {
            return Err(finish_failure(&mut guard, tail.take(), &format!("process exited ({status})")));
        }

        let remaining = cfg.timeout.saturating_sub(started.elapsed());
        let call_timeout = remaining.min(Duration::from_millis(1000)).max(Duration::from_millis(1));
        match agent.get(&health_url).timeout(call_timeout).call() {
            Ok(resp) if resp.status() == 200 => {
                if cancel.is_cancelled() {
                    return Err(ProbeError::Cancelled);
                }
                if let Ok(Some(status)) = guard.try_wait() {
                    return Err(finish_failure(&mut guard, tail.take(), &format!("process exited ({status})")));
                }
                break;
            }
            Ok(_) | Err(_) => {
                if cancel.is_cancelled() {
                    return Err(ProbeError::Cancelled);
                }
                if started.elapsed() >= cfg.timeout {
                    return Err(ProbeError::TimedOut);
                }
                if let Ok(Some(status)) = guard.try_wait() {
                    return Err(finish_failure(&mut guard, tail.take(), &format!("process exited ({status})")));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    // 2. Send minimal inference request so GPU compute is truly exercised.
    let remaining = cfg.timeout.saturating_sub(started.elapsed());
    if remaining.is_zero() {
        return Err(ProbeError::TimedOut);
    }

    let payload = json!({
        "model": "local",
        "messages": [{ "role": "user", "content": "hi" }],
        "max_tokens": 4,
        "temperature": 0,
        "stream": false,
    });
    let (tx, rx) = mpsc::channel::<Result<(u16, String), String>>();
    let req_agent = agent.clone();
    let req_url = chat_url.clone();
    std::thread::Builder::new()
        .name("accel-probe-chat".into())
        .spawn(move || {
            let outcome = match req_agent.post(&req_url).timeout(remaining).send_json(payload) {
                Ok(resp) => {
                    let status = resp.status();
                    match resp.into_string() {
                        Ok(body) => Ok((status, body)),
                        Err(e) => Err(format!("reading inference response failed: {e}")),
                    }
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    let detail = body.trim();
                    if detail.is_empty() {
                        Err(format!("inference request returned HTTP {code}"))
                    } else {
                        Err(format!("inference request returned HTTP {code}: {detail}"))
                    }
                }
                Err(e) => Err(format!("inference request failed: {e}")),
            };
            let _ = tx.send(outcome);
        })
        .map_err(|e| finish_failure(&mut guard, tail.take(), &format!("failed to start inference check: {e}")))?;

    let outcome = loop {
        if cancel.is_cancelled() {
            return Err(ProbeError::Cancelled);
        }
        if started.elapsed() >= cfg.timeout {
            return Err(ProbeError::TimedOut);
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(res) => break res,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(status)) = guard.try_wait() {
                    return Err(finish_failure(&mut guard, tail.take(), &format!("process exited during inference ({status})")));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(finish_failure(&mut guard, tail.take(), "inference check terminated unexpectedly"));
            }
        }
    };

    let (status, body) = match outcome {
        Ok(pair) => pair,
        Err(msg) => return Err(finish_failure(&mut guard, tail.take(), &msg)),
    };
    if status != 200 {
        return Err(finish_failure(&mut guard, tail.take(), &format!("inference request returned HTTP {status}")));
    }
    let parsed: Value = match serde_json::from_str(&body) {
        Ok(v) => v,
        Err(e) => return Err(finish_failure(&mut guard, tail.take(), &format!("invalid inference JSON response: {e}"))),
    };
    if !parsed.is_object() {
        return Err(finish_failure(&mut guard, tail.take(), "inference response was not a JSON object"));
    }
    if let Some(err) = parsed.get("error").filter(|v| !v.is_null()) {
        let msg = err.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| err.to_string());
        return Err(finish_failure(&mut guard, tail.take(), &msg));
    }

    guard.stop();
    if let Some(t) = tail.take() {
        let _ = t.finished(Duration::from_millis(100));
    }
    Ok(ProbeReport { mode: cfg.mode, elapsed_ms: started.elapsed().as_millis() as u64 })
}

fn is_existing_file(path: &Path) -> bool {
    path.is_file()
}

/// Apply `target` to `settings.gpu_accel` only when `probe(target)` returns `Ok`.
/// On `Err`, `settings.gpu_accel` is left strictly unchanged.
pub fn apply_after_probe<F>(settings: &mut Settings, target: AccelMode, probe: F) -> Result<ProbeReport, ProbeError>
where
    F: FnOnce(AccelMode) -> Result<ProbeReport, ProbeError>,
{
    let report = probe(target)?;
    settings.gpu_accel = target.as_str().to_string();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accel_mode_round_trips_and_defaults_lossily() {
        for mode in [AccelMode::Auto, AccelMode::Gpu, AccelMode::GpuNoBf16, AccelMode::Cpu] {
            assert_eq!(AccelMode::from_str_lossy(mode.as_str()), mode);
        }
        assert_eq!(AccelMode::from_str_lossy("GPU"), AccelMode::Gpu);
        assert_eq!(AccelMode::from_str_lossy("unknown"), AccelMode::Auto);
        let modes = AccelMode::desktop_modes();
        assert!(modes.contains(&AccelMode::Auto));
        assert!(modes.contains(&AccelMode::Gpu));
        assert!(modes.contains(&AccelMode::Cpu));
        if cfg!(target_os = "macos") {
            assert!(modes.contains(&AccelMode::GpuNoBf16));
        }
    }

    #[test]
    fn probe_command_sets_mode_specific_flags_and_env() {
        let make = |mode, device: Option<&str>| ProbeConfig {
            binary: PathBuf::from("/tmp/llama-server"),
            model: PathBuf::from("/tmp/model.gguf"),
            mode,
            device: device.map(str::to_string),
            timeout: Duration::from_secs(5),
        };
        let args = |cfg: &ProbeConfig| -> Vec<String> { build_probe_command(cfg, 12345).get_args().map(|a| a.to_string_lossy().into_owned()).collect() };

        let cpu = args(&make(AccelMode::Cpu, Some("Vulkan0")));
        assert!(cpu.windows(2).any(|w| w == ["--device", "none"]));
        assert!(cpu.windows(2).any(|w| w == ["-ngl", "0"]));
        assert!(cpu.windows(2).any(|w| w == ["-c", "512"]));
        assert!(cpu.windows(2).any(|w| w == ["-np", "1"]));

        let gpu = args(&make(AccelMode::Gpu, Some("Vulkan1")));
        assert!(gpu.windows(2).any(|w| w == ["--device", "Vulkan1"]));
        assert!(gpu.windows(2).any(|w| w == ["-ngl", "auto"]));
        assert!(gpu.windows(2).any(|w| w == ["--fit", "on"]));
        assert!(gpu.windows(2).any(|w| w == ["-fa", "on"]));

        let no_bf16_cmd = build_probe_command(&make(AccelMode::GpuNoBf16, None), 12345);
        assert!(no_bf16_cmd.get_envs().any(|(k, v)| k == metal::BF16_OFF && v == Some(std::ffi::OsStr::new("1"))));

        let auto = args(&make(AccelMode::Auto, None));
        assert!(auto.windows(2).any(|w| w == ["-ngl", "auto"]));
        assert!(auto.windows(2).any(|w| w == ["--fit", "on"]));
        assert!(auto.windows(2).any(|w| w == ["-fa", "auto"]));
    }

    #[test]
    fn apply_after_probe_failure_leaves_settings_unchanged() {
        let mut settings = Settings { gpu_accel: "cpu".into(), ..Settings::default() };
        let err = apply_after_probe(&mut settings, AccelMode::Gpu, |_| Err(ProbeError::Failed("shader compile error".into()))).unwrap_err();
        assert_eq!(err, ProbeError::Failed("shader compile error".into()));
        assert_eq!(settings.gpu_accel, "cpu");
    }

    #[test]
    fn missing_binary_or_model_fail_fast() {
        let dir = std::env::temp_dir().join(format!("alcyo-accel-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, b"fake").unwrap();

        let cfg = ProbeConfig {
            binary: dir.join("nope"),
            model: model.clone(),
            mode: AccelMode::Cpu,
            device: None,
            timeout: Duration::from_secs(2),
        };
        assert_eq!(probe_acceleration(&cfg, &ProbeCancel::new()), Err(ProbeError::MissingBinary));

        let cfg = ProbeConfig {
            binary: model.clone(),
            model: dir.join("missing.gguf"),
            mode: AccelMode::Cpu,
            device: None,
            timeout: Duration::from_secs(2),
        };
        assert_eq!(probe_acceleration(&cfg, &ProbeCancel::new()), Err(ProbeError::MissingModel));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn informative_error_prefers_diagnostic_error_lines() {
        let log = "I loading model\nE ggml_vulkan: error: out of memory allocating buffer\nI exiting";
        assert_eq!(informative_error(log, "fallback"), "E ggml_vulkan: error: out of memory allocating buffer");
        assert_eq!(informative_error("", "fallback"), "fallback");
    }

    #[cfg(unix)]
    fn write_exec(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::write(path, script).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn probe_success_against_mock_http_server_updates_settings() {
        let dir = std::env::temp_dir().join(format!("alcyo-accel-ok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, b"mock").unwrap();
        let mock = dir.join("mock-llama-server");
        write_exec(
            &mock,
            r#"#!/usr/bin/env python3
import http.server, json, socketserver, sys

args = sys.argv[1:]
port = int(args[args.index("--port") + 1])

class FastHTTPServer(http.server.HTTPServer):
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name = "127.0.0.1"
        self.server_port = self.server_address[1]

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        pass
    def do_GET(self):
        if self.path == "/health":
            resp = b'{"status":"ok"}'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(resp)))
            self.end_headers()
            self.wfile.write(resp)
        else:
            self.send_response(404)
            self.end_headers()
    def do_POST(self):
        if self.path == "/v1/chat/completions":
            length = int(self.headers.get("Content-Length", "0"))
            raw = self.rfile.read(length)
            body = json.loads(raw.decode("utf-8"))
            assert body.get("max_tokens") == 4
            assert body["messages"][0]["content"] == "hi"
            resp = json.dumps({"choices": [{"message": {"role": "assistant", "content": "ok"}}]}).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(resp)))
            self.end_headers()
            self.wfile.write(resp)
        else:
            self.send_response(404)
            self.end_headers()

FastHTTPServer(("127.0.0.1", port), Handler).serve_forever()
"#,
        );

        let mut settings = Settings { gpu_accel: "auto".into(), ..Settings::default() };
        let cfg = ProbeConfig { binary: mock, model, mode: AccelMode::Gpu, device: None, timeout: Duration::from_secs(30) };
        let cancel = ProbeCancel::new();
        let report = apply_after_probe(&mut settings, AccelMode::Gpu, |mode| {
            let mut c = cfg.clone();
            c.mode = mode;
            probe_acceleration(&c, &cancel)
        })
        .unwrap();
        assert_eq!(report.mode, AccelMode::Gpu);
        assert_eq!(settings.gpu_accel, "gpu");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn probe_failure_from_stderr_leaves_settings_unchanged() {
        let dir = std::env::temp_dir().join(format!("alcyo-accel-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, b"mock").unwrap();
        let mock = dir.join("mock-llama-server");
        write_exec(
            &mock,
            r#"#!/bin/sh
echo "I starting" >&2
echo "E MTLLibraryErrorDomain: failed to compile shader" >&2
exit 1
"#,
        );

        let mut settings = Settings { gpu_accel: "auto".into(), ..Settings::default() };
        let cfg = ProbeConfig { binary: mock, model, mode: AccelMode::Gpu, device: None, timeout: Duration::from_secs(15) };
        let err = apply_after_probe(&mut settings, AccelMode::Gpu, |mode| {
            let mut c = cfg.clone();
            c.mode = mode;
            probe_acceleration(&c, &ProbeCancel::new())
        })
        .unwrap_err();
        match err {
            ProbeError::Failed(msg) => assert!(msg.contains("MTLLibraryErrorDomain"), "unexpected message: {msg}"),
            other => panic!("expected Failed, got {other:?}"),
        }
        assert_eq!(settings.gpu_accel, "auto");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn probe_inference_error_json_fails_and_leaves_settings_unchanged() {
        let dir = std::env::temp_dir().join(format!("alcyo-accel-jsonerr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, b"mock").unwrap();
        let mock = dir.join("mock-llama-server");
        write_exec(
            &mock,
            r#"#!/usr/bin/env python3
import http.server, json, socketserver, sys

args = sys.argv[1:]
port = int(args[args.index("--port") + 1])

class FastHTTPServer(http.server.HTTPServer):
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name = "127.0.0.1"
        self.server_port = self.server_address[1]

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        pass
    def do_GET(self):
        resp = b'{"status":"ok"}'
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(resp)))
        self.end_headers()
        self.wfile.write(resp)
    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        self.rfile.read(length)
        resp = json.dumps({"error": {"message": "gpu compute kernel failed"}}).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(resp)))
        self.end_headers()
        self.wfile.write(resp)

FastHTTPServer(("127.0.0.1", port), Handler).serve_forever()
"#,
        );

        let mut settings = Settings { gpu_accel: "cpu".into(), ..Settings::default() };
        let cfg = ProbeConfig { binary: mock, model, mode: AccelMode::Gpu, device: None, timeout: Duration::from_secs(30) };
        let err = apply_after_probe(&mut settings, AccelMode::Gpu, |mode| {
            let mut c = cfg.clone();
            c.mode = mode;
            probe_acceleration(&c, &ProbeCancel::new())
        })
        .unwrap_err();
        match err {
            ProbeError::Failed(msg) => assert!(msg.contains("gpu compute kernel failed"), "unexpected message: {msg}"),
            other => panic!("expected Failed, got {other:?}"),
        }
        assert_eq!(settings.gpu_accel, "cpu");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn probe_cancellation_kills_child_and_leaves_settings_unchanged() {
        let dir = std::env::temp_dir().join(format!("alcyo-accel-cancel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, b"mock").unwrap();
        let pid_file = dir.join("child.pid");
        let mock = dir.join("mock-llama-server");
        write_exec(
            &mock,
            &format!(
                "#!/bin/sh\necho $$ > \"{}\"\nexec sleep 60\n",
                pid_file.display()
            ),
        );

        let cancel = ProbeCancel::new();
        let cancel_bg = cancel.clone();
        let pid_wait = pid_file.clone();
        let killer = std::thread::spawn(move || {
            let start = Instant::now();
            while !pid_wait.exists() && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
            cancel_bg.cancel();
        });

        let mut settings = Settings { gpu_accel: "auto".into(), ..Settings::default() };
        let cfg = ProbeConfig { binary: mock, model, mode: AccelMode::Gpu, device: None, timeout: Duration::from_secs(15) };
        let err = apply_after_probe(&mut settings, AccelMode::Gpu, |mode| {
            let mut c = cfg.clone();
            c.mode = mode;
            probe_acceleration(&c, &cancel)
        })
        .unwrap_err();
        killer.join().unwrap();

        assert_eq!(err, ProbeError::Cancelled);
        assert_eq!(settings.gpu_accel, "auto");

        // Verify the child subprocess is dead and reaped.
        let pid_str = std::fs::read_to_string(&pid_file).expect("pid file written");
        let pid: i32 = pid_str.trim().parse().expect("valid pid");
        #[cfg(target_os = "linux")]
        {
            let proc_stat = std::fs::read_to_string(format!("/proc/{pid}/stat"));
            assert!(
                proc_stat.is_err() || proc_stat.as_deref().is_ok_and(|s| s.contains(") Z ")),
                "child pid {pid} still alive"
            );
        }
        #[cfg(all(unix, not(target_os = "linux")))]
        {
            let status = Command::new("kill").args(["-0", &pid.to_string()]).status().unwrap();
            assert!(!status.success(), "child pid {pid} still alive");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn probe_timeout_kills_child_and_returns_timed_out() {
        let dir = std::env::temp_dir().join(format!("alcyo-accel-timeout-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("model.gguf");
        std::fs::write(&model, b"mock").unwrap();
        let pid_file = dir.join("child.pid");
        let mock = dir.join("mock-llama-server");
        write_exec(
            &mock,
            &format!("#!/bin/sh\necho $$ > \"{}\"\nexec sleep 60\n", pid_file.display()),
        );

        let cfg = ProbeConfig { binary: mock, model, mode: AccelMode::Gpu, device: None, timeout: Duration::from_millis(250) };
        let err = probe_acceleration(&cfg, &ProbeCancel::new()).unwrap_err();
        assert_eq!(err, ProbeError::TimedOut);

        if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
            let pid: i32 = pid_str.trim().parse().unwrap();
            #[cfg(target_os = "linux")]
            {
                let proc_stat = std::fs::read_to_string(format!("/proc/{pid}/stat"));
                assert!(proc_stat.is_err() || proc_stat.as_deref().is_ok_and(|s| s.contains(") Z ")), "child pid {pid} still alive");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
