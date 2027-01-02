// Copyright 2026 Andreas Huber
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Author: Andreas Huber

//! Runs a program with a time limit.

use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub struct Finished {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

/// What a program has written is there when it ends. More could only come from a helper that lives on.
const REST: Duration = Duration::from_secs(1);

/// `None` when the time was up. The program is stopped then, but not what it has started.
pub fn run(command: Command, timeout: Duration) -> std::io::Result<Option<Finished>> {
    run_until(command, timeout, |child| {
        let _ = child.kill();
    })
}

/// Like `run`, but its helpers are stopped too, such as a plugin that waits for a sign-in.
pub fn run_with_helpers(
    #[cfg_attr(not(unix), allow(unused_mut))] mut command: Command,
    timeout: Duration,
) -> std::io::Result<Option<Finished>> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    run_until(command, timeout, |child| {
        #[cfg(unix)]
        if let Ok(group) = i32::try_from(child.id()) {
            // SAFETY: only sends a signal. The child leads this group and has not been waited for, so the number is its own.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        #[cfg(windows)]
        {
            let mut stop = Command::new("taskkill");
            stop.args(["/T", "/F", "/PID", &child.id().to_string()]);
            hide_console(&mut stop);
            let _ = stop.output();
        }
        let _ = child.kill();
    })
}

#[cfg(windows)]
pub fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: a console would flash up for every call.
    command.creation_flags(0x0800_0000);
}

fn run_until(
    mut command: Command,
    timeout: Duration,
    stop: impl FnOnce(&mut Child),
) -> std::io::Result<Option<Finished>> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    hide_console(&mut command);
    let mut child = command.spawn()?;
    let stdout = read_all(child.stdout.take().unwrap());
    let stderr = read_all(child.stderr.take().unwrap());
    let end = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() > end {
            stop(&mut child);
            let _ = child.wait();
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(10));
    };
    let rest = Instant::now() + REST;
    Ok(Some(Finished {
        status,
        stdout: stdout.text(rest),
        stderr: stderr.text(rest),
    }))
}

/// Reads on its own thread, because a full pipe would stop the program.
struct Output {
    bytes: Arc<Mutex<Vec<u8>>>,
    ended: Receiver<()>,
}

impl Output {
    /// Waits for the end, but not longer than until `end`: a helper may hold the pipe open for ever.
    fn text(self, end: Instant) -> String {
        let _ = self
            .ended
            .recv_timeout(end.saturating_duration_since(Instant::now()));
        String::from_utf8_lossy(&self.bytes.lock().unwrap()).into_owned()
    }
}

fn read_all(mut pipe: impl Read + Send + 'static) -> Output {
    let bytes = Arc::new(Mutex::new(Vec::new()));
    let (sender, ended) = channel();
    let all = bytes.clone();
    thread::spawn(move || {
        let mut part = [0; 16 * 1024];
        loop {
            match pipe.read(&mut part) {
                Ok(0) => break,
                Ok(count) => all.lock().unwrap().extend_from_slice(&part[..count]),
                Err(error) if error.kind() == ErrorKind::Interrupted => (),
                Err(_) => break,
            }
        }
        let _ = sender.send(());
    });
    Output { bytes, ended }
}

pub fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => path.into(),
    }
}

/// The configured path if there is one, otherwise the first of the usual ones that exists.
pub fn find(
    name: &str,
    configured: &str,
    usual: impl IntoIterator<Item = PathBuf>,
) -> Result<PathBuf, String> {
    let is_file = |path: &Path| path.is_file();
    if !configured.trim().is_empty() {
        let path = expand_home(configured.trim());
        return if is_file(&path) {
            Ok(path)
        } else {
            Err(format!("{name} not found: {}", path.display()))
        };
    }
    usual
        .into_iter()
        .find(|path| is_file(path))
        .ok_or_else(|| format!("{name} not found"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn does_not_wait_for_a_helper_that_lives_on() {
        let start = Instant::now();
        let finished = run(shell("sleep 8 & echo done"), Duration::from_secs(20));
        assert_eq!(finished.unwrap().unwrap().stdout, "done\n");
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn reads_more_than_a_pipe_holds() {
        let script = "head -c 300000 /dev/zero";
        let finished = run(shell(script), Duration::from_secs(20)).unwrap();
        assert_eq!(finished.unwrap().stdout.len(), 300_000);
    }

    #[test]
    fn stops_the_helpers_when_the_time_is_up() {
        let mark = std::env::temp_dir().join(format!("nuskuwatch-helper-{}", std::process::id()));
        let script = format!("(sleep 1; touch '{}') & wait", mark.display());
        let finished = run_with_helpers(shell(&script), Duration::from_millis(200));
        assert!(finished.unwrap().is_none());
        thread::sleep(Duration::from_millis(1500));
        assert!(!mark.exists());
    }
}
