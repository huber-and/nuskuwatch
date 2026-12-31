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
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use nuskuwatch_core::config::Log;
use nuskuwatch_core::lang::t;
use nuskuwatch_core::process::{self, expand_home};

/// NabuEdit asks the cluster first and then waits up to 20 seconds for its window.
const TIMEOUT: Duration = Duration::from_secs(120);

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
    if finished.stderr.contains("unknown option --log") {
        return Err(t(
            "Dieses NabuEdit ist zu alt, um Logs von außen zu öffnen. Bitte aktualisieren.",
            "This NabuEdit is too old to open logs from outside. Please update it.",
        )
        .into());
    }
    let line = finished.stderr.lines().next().unwrap_or_default().trim();
    Err(if line.is_empty() {
        t(
            "NabuEdit konnte das Log nicht öffnen",
            "NabuEdit could not open the log",
        )
        .into()
    } else {
        line.into()
    })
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

    #[test]
    fn says_where_it_looked() {
        assert!(find("/no/NabuEdit.app")
            .unwrap_err()
            .contains("/no/NabuEdit.app"));
    }
}
