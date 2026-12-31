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

//! Tells the user about failures and recoveries. What happens at about the same time becomes one message.

use crate::lang::t;
use crate::state::Notice;

/// A failed network or a cluster takes several entries with it, though not in the same second.
const GATHER: i64 = 3_000;
/// More than these are only counted.
const NAMED: usize = 3;

#[derive(Default)]
pub struct Notices {
    waiting: Vec<(Notice, String, String)>,
    since: i64,
    pub muted_until: Option<i64>,
}

impl Notices {
    pub fn add(&mut self, notice: Notice, name: &str, message: &str, now: i64) {
        if self.is_muted(now) {
            return;
        }
        if self.waiting.is_empty() {
            self.since = now;
        }
        self.waiting.push((notice, name.into(), message.into()));
    }

    pub fn mute(&mut self, until: Option<i64>) {
        self.muted_until = until;
        self.waiting.clear();
    }

    pub fn is_muted(&mut self, now: i64) -> bool {
        if self.muted_until.is_some_and(|until| until <= now) {
            self.muted_until = None;
        }
        self.muted_until.is_some()
    }

    /// Titles and texts that are due.
    pub fn take(&mut self, now: i64) -> Vec<(String, String)> {
        if self.waiting.is_empty() || (0..GATHER).contains(&(now - self.since)) {
            return Vec::new();
        }
        let waiting = std::mem::take(&mut self.waiting);
        [Notice::Down, Notice::Recovered]
            .into_iter()
            .filter_map(|notice| {
                let these: Vec<_> = waiting.iter().filter(|it| it.0 == notice).collect();
                summary(notice, &these)
            })
            .collect()
    }
}

fn summary(notice: Notice, these: &[&(Notice, String, String)]) -> Option<(String, String)> {
    let down = notice == Notice::Down;
    match these {
        [] => None,
        [(_, name, message)] => {
            let title = if down {
                t(format!("{name} ist gestört"), format!("{name} is down"))
            } else {
                t(format!("{name} läuft wieder"), format!("{name} is back up"))
            };
            Some((title, message.clone()))
        }
        several => {
            let count = several.len();
            let title = if down {
                t(
                    format!("{count} Systeme sind gestört"),
                    format!("{count} systems are down"),
                )
            } else {
                t(
                    format!("{count} Systeme laufen wieder"),
                    format!("{count} systems are back up"),
                )
            };
            let names: Vec<&str> = several.iter().take(NAMED).map(|it| it.1.as_str()).collect();
            let more = if count > NAMED { " …" } else { "" };
            Some((title, format!("{}{more}", names.join(", "))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gathers_what_happens_together() {
        let mut notices = Notices::default();
        for name in ["a", "b", "c", "d"] {
            notices.add(Notice::Down, name, "x", 1_000);
        }
        notices.add(Notice::Recovered, "e", "HTTP 200", 2_000);
        assert!(notices.take(3_000).is_empty());
        assert_eq!(
            notices.take(4_000),
            [
                ("4 systems are down".into(), "a, b, c …".into()),
                ("e is back up".to_string(), "HTTP 200".to_string())
            ]
        );
        assert!(notices.take(9_000).is_empty());
    }

    #[test]
    fn stays_quiet_while_muted() {
        let mut notices = Notices::default();
        notices.mute(Some(5_000));
        notices.add(Notice::Down, "a", "x", 1_000);
        assert!(notices.take(4_500).is_empty());
        notices.add(Notice::Down, "b", "x", 6_000);
        assert_eq!(notices.take(9_000).len(), 1);
    }
}
