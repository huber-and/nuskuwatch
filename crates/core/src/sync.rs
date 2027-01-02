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

//! NuskuBoard checks, and NuskuWatch takes over what it found. Both keep the same entries. If the board is silent, the
//! computer checks by itself.
//!
//! The board calls every few seconds. It tells what has changed, and the answer brings what the user has done on the
//! computer meanwhile.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest;
use serde::{Deserialize, Serialize};

use crate::config::{Config, Entry, Grafana};
use crate::monitor::{self, now, Monitor, Reading};
use crate::remote::{self, Message, Reply};
use crate::state::Track;

const CALL: Duration = Duration::from_secs(3);
const MORE: Duration = Duration::from_millis(100);
/// The computer may be off for hours.
const CALL_AGAIN: Duration = Duration::from_secs(15);

/// The part of the configuration that is the same on both devices. Secrets are no part of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    grafana: Vec<Grafana>,
    entries: Vec<Entry>,
    interval: u64,
    failures: u32,
    hold: u64,
}

impl Shared {
    fn of(config: &Config) -> Self {
        Self {
            grafana: config.grafana.clone(),
            entries: config.entries.clone(),
            interval: config.settings.interval,
            failures: config.settings.failures,
            hold: config.settings.hold,
        }
    }

    pub fn put_into(self, mut config: Config) -> Config {
        config.grafana = self.grafana;
        config.entries = self.entries;
        config.settings.interval = self.interval;
        config.settings.failures = self.failures;
        config.settings.hold = self.hold;
        config
    }

    fn mark(&self) -> String {
        let text = serde_json::to_vec(self).unwrap_or_default();
        remote::hex(digest::digest(&digest::SHA256, &text).as_ref())
    }
}

/// What is known about an entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub id: String,
    pub track: Track,
    pub reading: Option<Reading>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Report {
    /// Stands for the configuration. None if that cannot be read.
    config: Option<String>,
    /// A new device, which has nothing to say yet.
    empty: bool,
    /// Whether it can start kubectl.
    pub programs: bool,
    /// The configuration itself, if the computer wanted it.
    shared: Option<Shared>,
    /// Only what has changed since the last call.
    pub entries: Vec<Told>,
}

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct News {
    /// Changes when the computer has to be told everything again.
    pub run: u64,
    /// The computer would like to have the configuration.
    want: bool,
    /// It was changed on the computer.
    config: Option<Shared>,
    /// Logs that the user has seen, and when.
    pub confirmed: Vec<(String, i64)>,
    /// Entries that the user wants to have checked.
    pub check: Vec<String>,
}

/// The configurations when both were the same for the last time. They look different if the versions of the apps do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Agreed {
    board: String,
    own: String,
}

/// The side of the computer.
pub struct Desk {
    path: PathBuf,
    agreed: Mutex<Option<Agreed>>,
}

impl Desk {
    pub fn new(path: PathBuf) -> Self {
        let agreed = std::fs::read(&path).ok();
        let agreed = agreed.and_then(|it| serde_json::from_slice(&it).ok());
        Self {
            path,
            agreed: Mutex::new(agreed),
        }
    }

    /// `store` writes a configuration and puts it to use. Before that, `keep` puts the old one aside.
    pub fn hear(
        &self,
        monitor: &Monitor,
        report: Report,
        keep: impl FnOnce() -> Result<(), String>,
        store: impl FnOnce(Config) -> Result<(), String>,
    ) -> Result<News, String> {
        let mut news = News::default();
        let mut agreed = self.agreed.lock().unwrap();
        let config = monitor.config();
        let own = Shared::of(&config);
        let mark = own.mark();
        let mut same = false;
        if let (Some(board), None) = (&report.config, monitor.problem()) {
            let current = Agreed {
                board: board.clone(),
                own: mark.clone(),
            };
            let before = agreed.as_ref();
            let own_changed = before.is_none_or(|it| it.own != mark);
            let board_changed = before.is_none_or(|it| it.board != *board);
            if *board == mark || before == Some(&current) {
                same = true;
                self.agree(&mut agreed, current);
            } else if let Some(shared) = report.shared {
                if own_changed {
                    keep()?;
                }
                store(shared.put_into(config))?;
                let own = Shared::of(&monitor.config()).mark();
                let board = board.clone();
                self.agree(&mut agreed, Agreed { board, own });
                same = true;
            } else if report.empty || (own_changed && !board_changed) {
                news.config = Some(own);
            } else {
                // If both have changed, the board wins.
                news.want = true;
            }
        }
        monitor.hear(same, report.programs, report.entries, now(), &mut news);
        Ok(news)
    }

    fn agree(&self, agreed: &mut Option<Agreed>, now: Agreed) {
        if agreed.as_ref() == Some(&now) {
            return;
        }
        // Without it, the board wins after the next start. That is no reason to stop.
        if let Err(error) = crate::config::write(&self.path, &now) {
            eprintln!("nuskuwatch: {error}");
        }
        *agreed = Some(now);
    }
}

/// The side of the board: what the computer knows already.
#[derive(Default)]
struct Line {
    run: u64,
    told: HashMap<String, Told>,
    wanted: bool,
}

impl Line {
    fn report(&self, monitor: &Monitor) -> (Report, Vec<Told>) {
        let shared = Shared::of(&monitor.config());
        let all = monitor.tell();
        let new = all.iter().filter(|it| self.told.get(&it.id) != Some(*it));
        let report = Report {
            config: monitor.problem().is_none().then(|| shared.mark()),
            empty: shared.entries.is_empty(),
            programs: monitor.runs_programs(),
            // Before the first answer it is not known what the computer knows.
            entries: if self.run == 0 {
                Vec::new()
            } else {
                new.cloned().collect()
            },
            shared: self.wanted.then_some(shared),
        };
        (report, all)
    }

    /// Whether there is more to tell at once.
    fn hear(
        &mut self,
        monitor: &Monitor,
        sent: (Option<String>, Vec<Told>),
        news: News,
        store: impl FnOnce(Config) -> Result<(), String>,
    ) -> Result<bool, String> {
        let (mark, told) = sent;
        let again = news.run != self.run;
        self.told = if again {
            HashMap::new()
        } else {
            told.into_iter().map(|it| (it.id.clone(), it)).collect()
        };
        self.run = news.run;
        self.wanted = news.want;
        for (id, at) in &news.confirmed {
            monitor.confirm_until(id, *at);
        }
        for id in &news.check {
            monitor.check_now(Some(id));
        }
        if let Some(shared) = news.config {
            let config = monitor.config();
            // Unless the user has changed something here in the meantime.
            if mark == Some(Shared::of(&config).mark()) {
                store(shared.put_into(config))?;
                return Ok(true);
            }
        }
        Ok(again || news.want)
    }
}

/// Keeps the computer of the settings up to date, if there is one, until the app ends.
pub async fn run(monitor: Arc<Monitor>, store: impl Fn(Config) -> Result<(), String>) {
    let mut line = Line::default();
    let mut failed = false;
    loop {
        let wanted = !monitor.config().settings.computer.trim().is_empty();
        let called = if wanted {
            call(&monitor, &mut line, &store).await
        } else {
            Ok(false)
        };
        let (wait, problem) = match called {
            Ok(more) => {
                failed = false;
                (if more { MORE } else { CALL }, None)
            }
            // A single call may get lost.
            Err(_) if !failed => {
                failed = true;
                tokio::time::sleep(CALL).await;
                continue;
            }
            Err(error) => {
                line = Line::default();
                (CALL_AGAIN, Some(error))
            }
        };
        monitor.note_line(wanted.then(|| monitor::Line {
            connected: problem.is_none(),
            problem,
        }));
        tokio::time::sleep(wait).await;
    }
}

async fn call(
    monitor: &Monitor,
    line: &mut Line,
    store: impl Fn(Config) -> Result<(), String>,
) -> Result<bool, String> {
    let (host, code) = monitor.computer().await?;
    let (report, all) = line.report(monitor);
    let mark = report.config.clone();
    match remote::ask(&host, &code, &Message::Report(report)).await? {
        Reply::News(news) => line.hear(monitor, (mark, all), news, store),
        Reply::Opened => Err("?".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::entry;
    use crate::secrets::Secrets;
    use crate::state::{Outcome, State};
    use serde_json::json;
    use std::cell::Cell;

    fn device(entries: Vec<Entry>) -> Monitor {
        let mut config = Config {
            entries,
            ..Config::default()
        };
        config.settings.remote = true;
        Monitor::new(Ok(config), Secrets::new(true))
    }

    fn tcp(id: &str, port: u16) -> Entry {
        entry(
            id,
            json!({ "type": "tcp", "host": "a.example.com", "port": port }),
        )
    }

    struct Pair {
        board: Monitor,
        computer: Monitor,
        line: Line,
        desk: Desk,
        kept: Cell<u32>,
    }

    impl Pair {
        fn new(name: &str, board: Vec<Entry>, computer: Vec<Entry>) -> Self {
            let name = format!("nuskuwatch-sync-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = std::fs::remove_file(&path);
            Self {
                board: device(board),
                computer: device(computer),
                line: Line::default(),
                desk: Desk::new(path),
                kept: Cell::new(0),
            }
        }

        /// Calls until there is nothing more to say, through the form in which it travels.
        fn talk(&mut self) {
            for _ in 0..10 {
                let (report, all) = self.line.report(&self.board);
                let mark = report.config.clone();
                let report = serde_json::from_str(&serde_json::to_string(&report).unwrap());
                let (computer, board) = (&self.computer, &self.board);
                let store = |config| {
                    computer.replace(config);
                    Ok(())
                };
                let keep = || {
                    self.kept.set(self.kept.get() + 1);
                    Ok(())
                };
                let news = self.desk.hear(computer, report.unwrap(), keep, store);
                let store = |config| {
                    board.replace(config);
                    Ok(())
                };
                let more = self.line.hear(board, (mark, all), news.unwrap(), store);
                if !more.unwrap() {
                    return;
                }
            }
            panic!("they never agree");
        }

        fn ids(&self) -> (Vec<String>, Vec<String>) {
            let ids = |it: &Monitor| it.config().entries.iter().map(|it| it.id.clone()).collect();
            (ids(&self.board), ids(&self.computer))
        }

        fn change(monitor: &Monitor, entries: Vec<Entry>) {
            let config = monitor.config();
            monitor.replace(Config { entries, ..config });
        }
    }

    #[test]
    fn a_change_reaches_the_other_device_and_the_board_wins() {
        let mut pair = Pair::new("config", vec![tcp("a", 1)], vec![tcp("b", 1)]);
        let both = |id: &str| (vec![id.to_string()], vec![id.to_string()]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("a"), 1));
        Pair::change(&pair.computer, vec![tcp("c", 1)]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("c"), 1));
        Pair::change(&pair.board, vec![tcp("d", 1)]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("d"), 1));
        Pair::change(&pair.board, vec![tcp("e", 1)]);
        Pair::change(&pair.computer, vec![tcp("f", 1)]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("e"), 2));
        // What belongs to one device stays there.
        assert!(pair.computer.config().settings.remote);
        // Also after the next start of the computer.
        pair.desk = Desk::new(pair.desk.path.clone());
        Pair::change(&pair.computer, vec![tcp("g", 1)]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("g"), 2));
        std::fs::remove_file(&pair.desk.path).unwrap();
    }

    #[test]
    fn a_new_board_gets_the_entries_and_a_broken_one_changes_nothing() {
        let mut pair = Pair::new("new", vec![], vec![tcp("a", 1)]);
        pair.board = Monitor::new(Err("broken".into()), Secrets::new(true));
        pair.talk();
        assert_eq!(pair.ids(), (vec![], vec!["a".into()]));
        assert_eq!(pair.computer.status().board, Some(false));
        pair.board = device(vec![]);
        pair.line = Line::default();
        pair.talk();
        assert_eq!(pair.ids(), (vec!["a".into()], vec!["a".into()]));
        assert_eq!(pair.computer.status().board, Some(true));
        std::fs::remove_file(&pair.desk.path).unwrap();
    }

    #[test]
    fn the_computer_takes_over_what_the_board_found() {
        let entries = || vec![tcp("a", 1), tcp("b", 2)];
        let mut pair = Pair::new("state", entries(), entries());
        pair.talk();
        pair.board.note_outcome("a", Outcome::new(State::Down, "x"));
        pair.board.note_outcome("a", Outcome::new(State::Down, "x"));
        pair.board.note_outcome("b", Outcome::new(State::Ok, "y"));
        pair.talk();
        let states = |it: &Monitor| {
            let status = it.status();
            status
                .entries
                .iter()
                .map(|it| it.state())
                .collect::<Vec<_>>()
        };
        assert_eq!(states(&pair.computer), [State::Down, State::Ok]);
        // Only what is new travels.
        assert!(pair.line.report(&pair.board).0.entries.is_empty());
        // So does what was found while the two had different entries.
        Pair::change(&pair.computer, vec![tcp("a", 1), tcp("b", 2), tcp("c", 3)]);
        pair.board
            .note_outcome("b", Outcome::new(State::Warning, "z"));
        pair.talk();
        Pair::change(&pair.computer, entries());
        pair.talk();
        pair.talk();
        assert_eq!(states(&pair.computer), [State::Down, State::Warning]);
        // A computer that was started again gets everything.
        pair.computer = device(entries());
        pair.talk();
        assert_eq!(states(&pair.computer), [State::Down, State::Warning]);
        std::fs::remove_file(&pair.desk.path).unwrap();
    }
}
