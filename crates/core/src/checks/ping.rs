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

use std::net::ToSocketAddrs;
use std::process::Command;
use std::time::Duration;

use super::offline;
use crate::lang::t;
use crate::process;
use crate::state::{Outcome, State};

/// Blocks for some seconds at most.
pub fn check(host: &str) -> Outcome {
    // An app started from the Finder has a short PATH.
    let mut command = Command::new(if !cfg!(target_os = "macos") {
        "ping"
    } else if only_ipv6(host) {
        "/sbin/ping6"
    } else {
        "/sbin/ping"
    });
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
    // On Windows, "host unreachable" counts as success. Only an answer has a time.
    let answered = finished
        .filter(|it| it.status.success())
        .filter(|it| time(&it.stdout).is_some());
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

/// macOS has a program of its own for IPv6.
fn only_ipv6(host: &str) -> bool {
    match (host, 0).to_socket_addrs() {
        Ok(mut addresses) => {
            let mut any = false;
            addresses.all(|it| {
                any = true;
                it.is_ipv6()
            }) && any
        }
        // An address with a zone, such as fe80::1%en0.
        Err(_) => host.contains(':'),
    }
}

/// From `time=12.3 ms`, `time<1ms` or, in German, `Zeit=12ms`. The summary has a space after the sign.
fn time(output: &str) -> Option<Duration> {
    output.lines().find_map(|line| {
        let before = &line[..line.rfind("ms")?];
        let number = before.trim_end().rsplit(['=', '<']).next()?;
        let millis: f64 = number.replace(',', ".").parse().ok()?;
        Duration::try_from_secs_f64(millis / 1000.0).ok()
    })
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
            ("Reply from ::1: time<1ms", 1),
            ("16 bytes from ::1, icmp_seq=0 hlim=64 time=2.166 ms", 2),
        ] {
            assert_eq!(time(line).unwrap().as_millis(), millis, "{line}");
        }
        for other in [
            "Request timed out.",
            "    Minimum = 0ms, Maximum = 0ms, Average = 0ms",
            "round-trip min/avg/max/stddev = 0.166/0.166/0.166/0.000 ms",
        ] {
            assert_eq!(time(other), None, "{other}");
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn reaches_this_computer() {
        assert_eq!(check("127.0.0.1").state, State::Ok);
        assert_eq!(check("::1").state, State::Ok);
    }
}
