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

//! A small file that says what went wrong, for whoever has to find out why. No secrets and no lines of logs.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use time::macros::format_description;
use time::OffsetDateTime;

/// Then it starts anew and keeps the one before.
const LARGEST: u64 = 256 * 1024;

struct Log {
    path: PathBuf,
    version: String,
    writing: Mutex<()>,
}

static LOG: OnceLock<Log> = OnceLock::new();

/// Once, at the start of the app. From then on it also holds why the app has crashed.
pub fn start(path: PathBuf, version: &str) {
    let log = Log {
        path,
        version: version.into(),
        writing: Mutex::new(()),
    };
    if LOG.set(log).is_err() {
        return;
    }
    note(&format!("version {version} starts"));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        note(&format!("crashed: {info}"));
        before(info);
    }));
}

pub fn path() -> PathBuf {
    LOG.get().map(|it| it.path.clone()).unwrap_or_default()
}

pub fn version() -> String {
    LOG.get().map(|it| it.version.clone()).unwrap_or_default()
}

pub fn note(text: &str) {
    eprintln!("nuskuwatch: {text}");
    let Some(log) = LOG.get() else {
        return;
    };
    // A crash while writing must not wait for itself.
    let _writing = log.writing.try_lock();
    // There is nobody left to tell.
    let _ = append(&log.path, text, LARGEST);
}

/// In UTC, for file names and lines.
pub fn stamp() -> String {
    let format = format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]Z");
    OffsetDateTime::now_utc().format(format).unwrap_or_default()
}

fn append(path: &Path, text: &str, largest: u64) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|it| it.len() > largest) {
        fs::rename(path, path.with_extension("old.log"))?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    // One line each, whatever a server has answered.
    let text: String = text.chars().take(2000).collect();
    let line = format!("{} {}\n", stamp(), text.replace(['\n', '\r'], " "));
    file.write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_small() {
        let name = format!("nuskuwatch-log-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let path = folder.join("a.log");
        append(&path, "first\nline", 10).unwrap();
        append(&path, "second", 10).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.ends_with("Z second\n") && text.lines().count() == 1);
        let old = fs::read_to_string(folder.join("a.old.log")).unwrap();
        assert!(old.ends_with("first line\n"));
        fs::remove_dir_all(folder).unwrap();
    }
}
