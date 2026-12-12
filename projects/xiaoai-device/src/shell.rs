//! Adapted from xiaoai-agent/src/shell.rs: bounded output and process-group cleanup.
use crate::base::AppError;
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use tokio::{io::AsyncReadExt, process::Command};

#[derive(Debug, Serialize, Deserialize)]
pub struct CommandResult {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

struct ProcessGroup(i32);
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        // 子进程可能是 tts_play.sh -> miplayer；取消必须清理整组。
        unsafe {
            libc::kill(-self.0, libc::SIGKILL);
        }
    }
}
async fn read_bounded(mut input: impl tokio::io::AsyncRead + Unpin) -> std::io::Result<String> {
    let mut captured = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = input.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        let remaining = 16384usize.saturating_sub(captured.len());
        captured.extend_from_slice(&buf[..n.min(remaining)]);
    }
    Ok(String::from_utf8_lossy(&captured).into_owned())
}
pub async fn run_shell(script: &str) -> Result<CommandResult, AppError> {
    let mut child = Command::new("/bin/sh")
        .args(["-c", script])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true)
        .spawn()?;
    let _group = ProcessGroup(child.id().ok_or("missing child pid")? as i32);
    let stdout = child.stdout.take().ok_or("missing stdout")?;
    let stderr = child.stderr.take().ok_or("missing stderr")?;
    let (status, out, err) =
        tokio::try_join!(child.wait(), read_bounded(stdout), read_bounded(stderr))?;
    Ok(CommandResult {
        stdout: out,
        stderr: err,
        exit_code: status.code().unwrap_or(-1),
    })
}
