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

//! Calls the `ping` of the system, because sending ICMP oneself needs special rights.

use std::process::Command;
use std::time::Duration;

use super::offline;
use crate::lang::t;
use crate::process;
use crate::state::{Outcome, State};

/// Blocks for some seconds at most.
pub fn check(host: &str) -> Outcome {
    let mut command = if cfg!(windows) {
        Command::new("ping")
    } else {
        // An app started from the Finder has a short PATH.
        Command::new(if cfg!(target_os = "macos") {
            "/sbin/ping"
        } else {
            "ping"
        })
    };
    if cfg!(windows) {
        command.args(["-n", "1", "-w", "5000"]);
    } else {
        // Without -t or -w it would wait on its own terms; the time limit below ends it.
        command.args(["-c", "1"]);
    }
    command.arg(host);
    let finished = match process::run(command, Duration::from_secs(6)) {
        Ok(finished) => finished,
        Err(error) => return Outcome::new(State::Unknown, format!("ping: {error}")),
    };
    // On Windows, "host unreachable" counts as success. Only an answer has a time to live.
    let answered = finished
        .filter(|it| it.status.success())
        .filter(|it| it.stdout.to_lowercase().contains("ttl="));
    match answered {
        Some(it) => {
            let outcome = Outcome::new(State::Ok, t("Erreichbar", "Reachable"));
            match time(&it.stdout) {
                Some(time) => outcome.latency(time),
                None => outcome,
            }
        }
        None => {
            offline().unwrap_or_else(|| Outcome::new(State::Down, t("Keine Antwort", "No answer")))
        }
    }
}

/// From `time=12.3 ms`, `time<1ms` or, in German, `Zeit=12ms`.
fn time(output: &str) -> Option<Duration> {
    let line = output
        .lines()
        .find(|line| line.to_lowercase().contains("ttl="))?;
    let before = &line[..line.rfind("ms")?];
    let number = before.trim_end().rsplit(['=', '<']).next()?;
    let millis: f64 = number.replace(',', ".").parse().ok()?;
    Duration::try_from_secs_f64(millis / 1000.0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_time_in_every_form() {
        for (line, millis) in [
            (
                "64 bytes from 1.1.1.1: icmp_seq=0 ttl=58 time=12.345 ms",
                12,
            ),
            ("Reply from 1.1.1.1: bytes=32 time<1ms TTL=58", 1),
            ("Antwort von 1.1.1.1: Bytes=32 Zeit=14ms TTL=58", 14),
        ] {
            assert_eq!(time(line).unwrap().as_millis(), millis, "{line}");
        }
        assert_eq!(time("Request timed out."), None);
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn reaches_this_computer() {
        assert_eq!(check("127.0.0.1").state, State::Ok);
    }
}
