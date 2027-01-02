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

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest;
use serde::{Deserialize, Serialize};

use crate::config::{self, Config, Entry, Grafana, FORMAT};
use crate::lang::t;
use crate::log;
use crate::monitor::{self, now, Monitor, Reading, SLACK};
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

impl Told {
    fn shift(&mut self, by: i64) {
        self.track.shift(by);
        if let Some(reading) = &mut self.reading {
            reading.shift(by);
        }
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Report {
    /// The board, as opposed to any other.
    id: String,
    /// That of the configuration.
    format: u32,
    /// The time of the board. Its clock may be wrong, or that of the computer.
    now: i64,
    /// Stands for the configuration. None if that cannot be read.
    config: Option<String>,
    /// A new device, which has nothing to say yet.
    empty: bool,
    /// The kinds of checks it can carry out.
    pub kinds: BTreeSet<String>,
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
    /// Entries that the user wants to have checked, each time with another number.
    pub check: Vec<(String, u64)>,
    /// What the computer found while the board was silent.
    pub newer: Vec<Told>,
}

/// The board this computer belongs to, and the configurations when both were the same for the last time. They look
/// different if the versions of the apps do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Agreed {
    id: String,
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

    /// Another board may come, such as after there is a new code.
    pub fn forget(&self) {
        *self.agreed.lock().unwrap() = None;
        let _ = std::fs::remove_file(&self.path);
    }

    /// `store` keeps the old configuration, writes the new one and puts it to use.
    pub fn hear(
        &self,
        monitor: &Monitor,
        mut report: Report,
        now: i64,
        store: impl FnOnce(Config) -> Result<(), String>,
    ) -> Result<News, String> {
        if report.format != FORMAT {
            return Err(remote::other_version());
        }
        let mut news = News::default();
        let mut agreed = self.agreed.lock().unwrap();
        // Two would overwrite each other forever.
        if agreed.as_ref().is_some_and(|it| it.id != report.id) {
            return Err(t(
                "NuskuWatch ist schon mit einem anderen NuskuBoard verbunden. Mit „Neuer Code“ löst du es.",
                "NuskuWatch is already connected with another NuskuBoard. \"New code\" ends that.",
            )
            .into());
        }
        let ahead = now - report.now;
        let ahead = if ahead.abs() < SLACK { 0 } else { ahead };
        report.entries.iter_mut().for_each(|it| it.shift(ahead));
        let config = monitor.config();
        let own = Shared::of(&config);
        let mark = own.mark();
        let mut same = false;
        if let (Some(board), None) = (&report.config, monitor.problem()) {
            let current = Agreed {
                id: report.id.clone(),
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
                if own_changed && before.is_some() {
                    log::note("both configurations were changed, so that of the board counts");
                }
                store(shared.put_into(config))?;
                let own = Shared::of(&monitor.config()).mark();
                self.agree(&mut agreed, Agreed { own, ..current });
                same = true;
            } else if (report.empty && before.is_none()) || (own_changed && !board_changed) {
                news.config = Some(own);
            } else {
                // If both have changed, the board wins.
                news.want = true;
            }
        }
        monitor.hear(same, report.kinds, report.entries, now, &mut news);
        news.newer.iter_mut().for_each(|it| it.shift(-ahead));
        news.confirmed.iter_mut().for_each(|(_, at)| *at -= ahead);
        Ok(news)
    }

    fn agree(&self, agreed: &mut Option<Agreed>, now: Agreed) {
        if agreed.as_ref() == Some(&now) {
            return;
        }
        // Without it, the board wins after the next start. That is no reason to stop.
        if let Err(error) = config::write(&self.path, &now) {
            log::note(&error);
        }
        *agreed = Some(now);
    }
}

/// A name for this board that no other one has. It stays the same.
pub fn identity(path: &Path) -> String {
    let known = std::fs::read(path).ok();
    let known = known.and_then(|it| serde_json::from_slice(&it).ok());
    known.unwrap_or_else(|| {
        let id = remote::new_code();
        if let Err(error) = config::write(path, &id) {
            log::note(&error);
        }
        id
    })
}

/// The side of the board: what the computer knows already.
#[derive(Default)]
struct Line {
    id: String,
    run: u64,
    /// The last wish of the user that was fulfilled, for each entry.
    checked: HashMap<String, u64>,
    told: HashMap<String, Told>,
    wanted: bool,
}

impl Line {
    fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            ..Self::default()
        }
    }

    fn report(&self, monitor: &Monitor) -> (Report, Vec<Told>) {
        let config = monitor.config();
        let shared = Shared::of(&config);
        let all = monitor.tell();
        let new = all.iter().filter(|it| self.told.get(&it.id) != Some(*it));
        let report = Report {
            id: self.id.clone(),
            format: FORMAT,
            now: now(),
            config: monitor.problem().is_none().then(|| shared.mark()),
            empty: shared.entries.is_empty(),
            kinds: monitor.kinds(&config),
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
        monitor.follow(news.newer);
        for (id, number) in news.check {
            // The computer repeats it until it has heard the result.
            if self.checked.get(&id) != Some(&number) {
                monitor.check_now(Some(&id));
                self.checked.insert(id, number);
            }
        }
        if let Some(shared) = news.config {
            let config = monitor.config();
            // Unless the user has changed something here in the meantime.
            if mark == Some(Shared::of(&config).mark()) {
                let new = shared.put_into(config);
                // The computer would send it again and again if this app could not keep all of it.
                let changed = Some(Shared::of(&new).mark()) != mark;
                if changed {
                    store(new)?;
                }
                return Ok(changed);
            }
        }
        Ok(again || news.want)
    }
}

/// Asks the computer of the settings to open something.
pub async fn open(monitor: &Monitor, request: remote::Request) -> Result<(), String> {
    let (computer, code) = computer(monitor).await?;
    remote::ask(&computer, &code, &Message::Open(request)).await?;
    Ok(())
}

/// The name of the computer of the settings and its code.
async fn computer(monitor: &Monitor) -> Result<(String, String), String> {
    let computer = monitor.config().settings.computer.trim().to_string();
    if computer.is_empty() {
        return Err(t("Kein Computer eingetragen", "No computer entered").into());
    }
    let code = monitor.secret(config::COMPUTER.into(), computer.clone());
    let code = code.await?.ok_or_else(|| {
        t(
            "Der Code für den Computer fehlt in den Einstellungen",
            "The code for the computer is missing in the settings",
        )
    })?;
    Ok((computer, code))
}

/// Keeps the computer of the settings up to date, if there is one, until the app ends. `id` is the name of this board.
pub async fn run(monitor: Arc<Monitor>, id: String, store: impl Fn(Config) -> Result<(), String>) {
    let mut line = Line::new(&id);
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
                line = Line::new(&id);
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
    let (host, code) = computer(monitor).await?;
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
        /// How often the computer took over the configuration of the board.
        kept: Cell<u32>,
        /// How far its clock is ahead.
        ahead: i64,
    }

    impl Pair {
        fn new(name: &str, board: Vec<Entry>, computer: Vec<Entry>) -> Self {
            let name = format!("nuskuwatch-sync-{name}-{}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = std::fs::remove_file(&path);
            Self {
                board: device(board),
                computer: device(computer),
                line: Line::new("one"),
                desk: Desk::new(path),
                kept: Cell::new(0),
                ahead: 0,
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
                    self.kept.set(self.kept.get() + 1);
                    computer.replace(config);
                    Ok(())
                };
                let now = now() + self.ahead;
                let news = self.desk.hear(computer, report.unwrap(), now, store);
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
        assert_eq!((pair.ids(), pair.kept.get()), (both("d"), 2));
        Pair::change(&pair.board, vec![tcp("e", 1)]);
        Pair::change(&pair.computer, vec![tcp("f", 1)]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("e"), 3));
        // What belongs to one device stays there.
        assert!(pair.computer.config().settings.remote);
        // Also after the next start of the computer.
        pair.desk = Desk::new(pair.desk.path.clone());
        Pair::change(&pair.computer, vec![tcp("g", 1)]);
        pair.talk();
        assert_eq!((pair.ids(), pair.kept.get()), (both("g"), 3));
        // The last one is gone for good.
        Pair::change(&pair.board, vec![]);
        pair.talk();
        assert_eq!(pair.ids(), (vec![], vec![]));
        std::fs::remove_file(&pair.desk.path).unwrap();
    }

    #[test]
    fn a_second_board_is_turned_away_until_there_is_a_new_code() {
        let mut pair = Pair::new("second", vec![tcp("a", 1)], vec![]);
        pair.talk();
        let other = device(vec![tcp("b", 1)]);
        let report = || Line::new("two").report(&other).0;
        let refused = pair
            .desk
            .hear(&pair.computer, report(), now(), |_| panic!("stored"));
        assert!(refused.is_err());
        pair.desk.forget();
        let heard = pair.desk.hear(&pair.computer, report(), now(), |_| Ok(()));
        assert!(heard.unwrap().want);
    }

    #[test]
    fn apps_with_other_formats_leave_each_other_alone() {
        let pair = Pair::new("format", vec![tcp("a", 1)], vec![]);
        let mut report = pair.line.report(&pair.board).0;
        report.format += 1;
        let heard = pair
            .desk
            .hear(&pair.computer, report, now(), |_| panic!("stored"));
        assert_eq!(heard, Err(remote::other_version()));
    }

    /// If this fails, raise `FORMAT`, give the file its number, and let the test write it with `UPDATE=1`.
    #[test]
    fn the_format_has_not_changed() {
        let grafana = json!([{ "id": "g", "name": "G", "url": "https://g" }]);
        let entries = vec![
            entry("a", json!({ "type": "http", "url": "https://a" })),
            tcp("b", 1),
            entry("c", json!({ "type": "tls", "host": "c", "port": 443 })),
            entry("d", json!({ "type": "ping", "host": "d" })),
            entry(
                "e",
                json!({ "type": "workloads", "context": "x", "namespace": "y" }),
            ),
            entry("f", json!({ "type": "grafana", "instance": "g" })),
            entry(
                "g",
                json!({ "type": "loki", "instance": "g", "query": "{}", "minutes": 5, "warning": 1, "down": 2 }),
            ),
        ];
        let config = Config {
            grafana: serde_json::from_value(grafana).unwrap(),
            entries,
            ..Config::default()
        };
        let text = serde_json::to_string_pretty(&Shared::of(&config)).unwrap() + "\n";
        let name = format!("test/format-{FORMAT}.json");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        if std::env::var_os("UPDATE").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &text).unwrap();
        }
        let known = std::fs::read_to_string(&path).unwrap();
        assert_eq!(known.replace('\r', ""), text);
    }

    #[test]
    fn clocks_may_differ() {
        for ahead in [-300_000, 300_000] {
            let entries = || vec![tcp("a", 1)];
            let mut pair = Pair::new(&format!("clock{ahead}"), entries(), entries());
            pair.ahead = ahead;
            pair.talk();
            pair.board.note_outcome("a", Outcome::new(State::Ok, "x"));
            pair.talk();
            let checked = |it: &Monitor| it.tell()[0].track.checked.unwrap();
            let apart = checked(&pair.computer) - checked(&pair.board);
            assert!((apart - ahead).abs() < 1_000, "{apart}");
            std::fs::remove_file(&pair.desk.path).unwrap();
        }
    }

    #[test]
    fn a_new_board_gets_the_entries_and_a_broken_one_changes_nothing() {
        let mut pair = Pair::new("new", vec![], vec![tcp("a", 1)]);
        pair.board = Monitor::new(Err("broken".into()), Secrets::new(true));
        pair.talk();
        assert_eq!(pair.ids(), (vec![], vec!["a".into()]));
        assert_eq!(pair.computer.status().board, Some(false));
        pair.board = device(vec![]);
        pair.line = Line::new("one");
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
