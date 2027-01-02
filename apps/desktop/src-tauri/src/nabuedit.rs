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

//! Shows logs in NabuEdit through its terminal command.

use std::env;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nuskuwatch_core::config::Log;
use nuskuwatch_core::lang::t;
use nuskuwatch_core::live::{Found, Tail};
use nuskuwatch_core::monitor::blocking;
use nuskuwatch_core::process::{self, expand_home};

/// NabuEdit asks the cluster first and then waits up to 20 seconds for its window.
const TIMEOUT: Duration = Duration::from_secs(120);
/// An old NabuEdit refuses at once.
const REFUSAL: Duration = Duration::from_millis(1500);
/// How long to wait before looking for new lines, and at most after failures.
const PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

pub fn find(configured: &str) -> Result<PathBuf, String> {
    let configured = configured.trim();
    let inside = |app: PathBuf| app.join("Contents/MacOS/nabuedit");
    if configured.ends_with(".app") {
        let program = inside(expand_home(configured));
        return process::find("NabuEdit", &program.to_string_lossy(), []);
    }
    let usual: Vec<PathBuf> = if cfg!(target_os = "macos") {
        ["/Applications/NabuEdit.app", "~/Applications/NabuEdit.app"]
            .map(|app| inside(expand_home(app)))
            .into()
    } else {
        ["LOCALAPPDATA", "ProgramFiles"]
            .iter()
            .filter_map(env::var_os)
            .map(|folder| PathBuf::from(folder).join("NabuEdit").join("nabuedit.exe"))
            .collect()
    };
    process::find("NabuEdit", configured, usual)
}

/// `seconds` leads to that long ago. Blocks until NabuEdit has taken over.
pub fn show(program: &Path, log: &Log, seconds: Option<i64>) -> Result<(), String> {
    let mut command = Command::new(program);
    command.args(arguments(log, seconds));
    let finished = process::run(command, TIMEOUT)
        .map_err(|error| format!("NabuEdit: {error}"))?
        .ok_or_else(|| t("NabuEdit antwortet nicht", "NabuEdit does not answer"))?;
    if finished.status.success() {
        return Ok(());
    }
    Err(problem(&finished.stderr))
}

/// What NabuEdit says when it ends with a failure.
fn problem(stderr: &str) -> String {
    let too_old = ["unknown option --log", "does not go with --log"];
    if too_old.iter().any(|it| stderr.contains(it)) {
        return t(
            "Dieses NabuEdit ist zu alt, um dieses Log zu öffnen. Bitte aktualisieren.",
            "This NabuEdit is too old to open this log. Please update it.",
        )
        .into();
    }
    let line = stderr.lines().next().unwrap_or_default().trim();
    if line.is_empty() {
        t(
            "NabuEdit konnte das Log nicht öffnen",
            "NabuEdit could not open the log",
        )
        .into()
    } else {
        line.into()
    }
}

/// Shows the log as it grows. Returns once it is shown, and goes on until its tab is closed.
pub async fn stream(
    program: PathBuf,
    title: String,
    mut tail: Tail,
    found: Option<Found>,
    failed: impl Fn(&str) + Send + 'static,
) -> Result<(), String> {
    let first = tail.first(found, now()).await?;
    let at = found.map(|it| tail.minute(it.from));
    let mut viewer = blocking(move || {
        let mut viewer = Viewer::start(&program, &title, at.as_deref())?;
        viewer.write(&first);
        let end = Instant::now() + REFUSAL;
        while Instant::now() < end {
            if let Some(result) = viewer.ended() {
                return result.map(|()| None);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok::<_, String>(Some(viewer))
    })
    .await?;
    tauri::async_runtime::spawn(async move {
        let mut pause = PAUSE;
        while let Some(mut open) = viewer.take() {
            let end = Instant::now() + pause;
            while Instant::now() < end {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if let Some(result) = open.ended() {
                    if let Err(error) = result {
                        failed(&error);
                    }
                    return;
                }
            }
            let text = match tail.next(now()).await {
                Ok(text) => {
                    pause = PAUSE;
                    text
                }
                Err(error) => {
                    nuskuwatch_core::log::note(&error.to_string());
                    pause = (pause * 2).min(LONGEST_PAUSE);
                    String::new()
                }
            };
            // A full pipe makes it wait.
            viewer = blocking(move || {
                open.write(&text);
                Some(open)
            })
            .await;
        }
    });
    Ok(())
}

fn now() -> i64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.unwrap_or_default().as_millis() as i64
}

/// The command of NabuEdit that reads lines. It ends when the tab is closed.
struct Viewer {
    child: Child,
    lines: Option<ChildStdin>,
}

impl Viewer {
    fn start(program: &Path, title: &str, at: Option<&str>) -> Result<Self, String> {
        let mut command = Command::new(program);
        command
            .args(["--cli", "--log", "-"])
            // In one piece, since a title may begin with a minus.
            .arg(format!("--title={title}"))
            .args(at.map(|it| format!("--at={it}")))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        process::hide_console(&mut command);
        let started = command.spawn();
        let mut child = started.map_err(|error| format!("NabuEdit: {error}"))?;
        let lines = child.stdin.take();
        Ok(Self { child, lines })
    }

    /// When it cannot be written any more, the command is about to end.
    fn write(&mut self, text: &str) {
        if let Some(lines) = &mut self.lines {
            let written = lines.write_all(text.as_bytes());
            if written.and_then(|()| lines.flush()).is_err() {
                self.lines = None;
            }
        }
    }

    /// How it ended, if it did.
    fn ended(&mut self) -> Option<Result<(), String>> {
        let status = match self.child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status,
            Err(error) => return Some(Err(format!("NabuEdit: {error}"))),
        };
        if status.success() {
            return Some(Ok(()));
        }
        let mut said = Vec::new();
        if let Some(stderr) = self.child.stderr.take() {
            let _ = stderr.take(4096).read_to_end(&mut said);
        }
        Some(Err(problem(&String::from_utf8_lossy(&said))))
    }
}

fn arguments(log: &Log, seconds: Option<i64>) -> Vec<String> {
    let mut args: Vec<String> = vec!["--cli".into(), "--log".into()];
    match log {
        Log::File { path } => args.push(expand_home(path).to_string_lossy().into_owned()),
        Log::Workload {
            context,
            namespace,
            workload,
        } => args.extend([
            workload.clone(),
            "--context".into(),
            context.clone(),
            "--namespace".into(),
            namespace.clone(),
        ]),
    }
    if let Some(seconds) = seconds {
        args.extend(["--at".into(), format!("-{}s", seconds.max(1))]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_log_and_the_time() {
        let log = Log::Workload {
            context: "c".into(),
            namespace: "n".into(),
            workload: "deployment/shop".into(),
        };
        assert_eq!(
            arguments(&log, Some(90)).join(" "),
            "--cli --log deployment/shop --context c --namespace n --at -90s"
        );
        let log = Log::File {
            path: "/a b.log".into(),
        };
        assert_eq!(arguments(&log, None), ["--cli", "--log", "/a b.log"]);
    }

    #[cfg(unix)]
    #[test]
    fn hands_over_lines_until_the_viewer_ends() {
        use std::os::unix::fs::PermissionsExt;
        let folder = env::temp_dir().join(format!("nuskuwatch-viewer-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let script = |name: &str, text: &str| {
            let path = folder.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            path
        };
        let wait = |viewer: &mut Viewer| loop {
            if let Some(result) = viewer.ended() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(10));
        };

        let out = folder.join("out");
        let reads = format!("read a; read b; echo \"$a $b $4 $5\" > '{}'", out.display());
        let mut viewer = Viewer::start(
            &script("reads", &reads),
            "Test › Shop",
            Some("2027-01-02 15:04"),
        )
        .unwrap();
        viewer.write("one\n");
        assert!(viewer.ended().is_none());
        viewer.write("two\n");
        assert_eq!(wait(&mut viewer), Ok(()));
        let read = std::fs::read_to_string(out).unwrap();
        assert_eq!(read, "one two --title=Test › Shop --at=2027-01-02 15:04\n");

        let old = "echo 'nabuedit: --title=x does not go with --log' >&2; exit 2";
        let mut viewer = Viewer::start(&script("old", old), "x", None).unwrap();
        let error = wait(&mut viewer).unwrap_err();
        assert!(error.contains("NabuEdit") && !error.contains("--title"));
        // Must not take the app down.
        viewer.write("more\n");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn says_where_it_looked() {
        assert!(find("/no/NabuEdit.app")
            .unwrap_err()
            .contains("/no/NabuEdit.app"));
    }
}
