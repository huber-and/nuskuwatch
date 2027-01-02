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

//! Decides when to check what, and keeps the results.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::sync::Notify;

use crate::config::{origin, Check, Config, Entry, Log, Loki};
use crate::dashboard::{self, Dashboard};
use crate::lang::t;
use crate::log;
use crate::notify::Notices;
use crate::secrets::Secrets;
use crate::state::{Outcome, State, Track};
use crate::sync::{News, Told};

/// How soon a failure gets its second look.
const RECHECK: i64 = 10_000;
/// The computer slept if the clock moved this much between two looks.
const SLEPT: i64 = 20_000;
/// Until the network is back after that.
const WAKE_UP: i64 = 5_000;
/// How often it is written down how far the logs were read. After a crash, a little is read twice.
const NOTE: i64 = 60_000;
/// After that much silence of NuskuBoard, the computer checks by itself.
const SILENCE: i64 = 120_000;
/// Until the board calls again after a pause of the computer, or until both have the same entries.
const SOON: i64 = 30_000;
/// The board calls every few seconds. After that much silence the line counts as broken.
const QUIET: i64 = 20_000;
/// How long the reason counts why the board was turned away. It tries again sooner.
const REFUSAL: i64 = 60_000;
/// The log names the same reason again after that.
const REFUSAL_NOTED: i64 = 600_000;
/// Clocks that differ less are taken as the same.
pub const SLACK: i64 = 2_000;

mod ask;
mod reading;

use ask::{Access, Context};
pub use reading::Reading;

pub fn now() -> i64 {
    let time = SystemTime::now().duration_since(UNIX_EPOCH);
    time.unwrap_or_default().as_millis() as i64
}

pub struct Monitor {
    inner: Mutex<Inner>,
    pub secrets: Arc<Secrets>,
    wake: Notify,
    /// Whether kubectl and ping can be started.
    programs: bool,
    /// Where it says how far the logs were read, so that the next start goes on from there.
    notes: Option<PathBuf>,
}

#[derive(Default)]
struct Inner {
    config: Config,
    /// Why there is no usable configuration.
    problem: Option<String>,
    tracks: HashMap<String, Track>,
    sources: HashMap<String, Source>,
    logs: HashMap<String, Reading>,
    /// When to write down how far the logs were read, if there is something new.
    note_due: Option<i64>,
    notices: Notices,
    last_look: i64,
    board: Option<Board>,
    /// When the board has called for the last time.
    heard: Option<i64>,
    /// On the board: whether the computer answers.
    line: Option<Line>,
    /// Why the board was turned away, and when.
    refused: Option<(String, i64)>,
    /// What the log says about that already, and since when.
    refusals: HashMap<String, i64>,
    adopted: Option<i64>,
    /// Logs that the user has seen here, and when. NuskuBoard may not know yet.
    confirmed: HashMap<String, i64>,
    /// Counts the checks that were started.
    runs: u64,
}

/// NuskuBoard, which checks for this computer.
#[derive(Debug)]
struct Board {
    /// Up to when it counts on the board, unless that calls again.
    until: i64,
    /// Changes when the board has to tell everything again.
    run: u64,
    /// Something was told while the two had different entries.
    missed: bool,
    /// What it can check.
    kinds: BTreeSet<String>,
    /// What the user wants to have checked, each time with another number.
    wanted: BTreeMap<String, u64>,
}

/// Something that is asked once for all entries that need it: a namespace, a Grafana, or just one server.
#[derive(Clone, Debug, Default)]
struct Source {
    due: i64,
    /// The check that is under way. The result of any other one is out of date.
    run: Option<u64>,
    /// The user asked for another look while one was under way.
    again: bool,
    /// Waits for the user to sign in.
    blocked: bool,
    /// The server gave no answer when kubectl wanted a sign-in.
    unreachable: bool,
}

/// One look at a source, for all entries that need it.
struct Job {
    run: u64,
    key: String,
    entries: Vec<Entry>,
    context: Context,
    /// Whether the server gave no answer the last time.
    unreachable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub overall: State,
    pub entries: Vec<EntryStatus>,
    pub muted_until: Option<i64>,
    pub problem: Option<String>,
    /// Whether NuskuBoard does the checks. None if it is not connected at all.
    pub board: Option<bool>,
    /// The line to the other device, if there is one. None if none is set up.
    pub line: Option<Line>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub connected: bool,
    /// Why not, if that is known.
    pub problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryStatus {
    id: String,
    name: String,
    group: String,
    system: String,
    symbol: String,
    kind: &'static str,
    state: State,
    since: i64,
    checked: Option<i64>,
    checking: bool,
    /// The last look failed, but that does not count yet.
    unconfirmed: bool,
    outcome: Option<Outcome>,
    link: Option<String>,
    has_log: bool,
    /// Whether there are charts to show.
    has_dashboard: bool,
    /// Something in a log that stays until the user has seen it.
    confirmable: bool,
    /// Turned off on purpose, so that "ok" does not mean that it runs.
    off: bool,
}

impl Monitor {
    pub fn new(config: Result<Config, String>, secrets: Secrets) -> Self {
        let (config, problem) = match config {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error)),
        };
        let inner = Inner {
            config,
            problem,
            ..Inner::default()
        };
        Self {
            inner: Mutex::new(inner),
            secrets: Arc::new(secrets),
            wake: Notify::new(),
            programs: true,
            notes: None,
        }
    }

    /// For a system that lets no app start another program, such as iPadOS.
    pub fn without_programs(self) -> Self {
        Self {
            programs: false,
            ..self
        }
    }

    pub fn runs_programs(&self) -> bool {
        self.programs
    }

    pub fn config(&self) -> Config {
        self.inner.lock().unwrap().config.clone()
    }

    pub fn problem(&self) -> Option<String> {
        self.inner.lock().unwrap().problem.clone()
    }

    /// Entries whose check stays the same keep what is known about them. Everything is looked at again.
    pub fn replace(&self, config: Config) {
        let mut inner = self.inner.lock().unwrap();
        let old = std::mem::replace(&mut inner.config, config);
        let same = |id: &str| {
            let find = |config: &Config| config.entries.iter().find(|it| it.id == id).cloned();
            let (before, after) = (find(&old), find(&inner.config));
            matches!((before, after), (Some(a), Some(b)) if a.check == b.check)
        };
        // At the start, the logs are known before anything else is.
        let logs: Vec<String> = inner.logs.keys().filter(|id| same(id)).cloned().collect();
        let kept: Vec<String> = inner.tracks.keys().filter(|id| same(id)).cloned().collect();
        inner.tracks.retain(|id, _| kept.contains(id));
        inner.logs.retain(|id, _| logs.contains(id));
        inner.sources.clear();
        inner.problem = None;
        if inner.config.settings.remote {
            let now = now();
            if let Some(board) = &mut inner.board {
                // Not everything is known any more.
                board.run = fresh(now);
                board.until = board.until.min(now + SOON);
            }
        } else {
            inner.board = None;
        }
        drop(inner);
        self.wake.notify_one();
    }

    /// Checks one entry or all of them now, also those that wait for a sign-in.
    pub fn check_now(&self, id: Option<&str>) {
        self.secrets.forget_refusals();
        let mut inner = self.inner.lock().unwrap();
        let now = now();
        let covered = |entry: &&Entry| {
            id.is_none_or(|id| entry.id == id) && !entry.paused && inner.is_covered(entry, now)
        };
        let entries = inner.config.entries.iter().filter(covered);
        let ids: Vec<String> = entries.map(|it| it.id.clone()).collect();
        if let Some(board) = &mut inner.board {
            board
                .wanted
                .extend(ids.into_iter().map(|it| (it, fresh(now))));
        }
        let keys: BTreeSet<String> = inner
            .config
            .entries
            .iter()
            .filter(|entry| id.is_none_or(|id| entry.id == id))
            .filter(|entry| !inner.is_covered(entry, now))
            .map(source_of)
            .collect();
        for key in keys {
            let source = inner.sources.entry(key).or_default();
            source.due = 0;
            source.blocked = false;
            source.again = source.run.is_some();
        }
        drop(inner);
        self.wake.notify_one();
    }

    /// The user has seen what a log said. Only newer lines count from here on.
    pub fn confirm(&self, id: &str) {
        let mut inner = self.inner.lock().unwrap();
        let now = now();
        if inner.confirm(id, now) {
            inner.confirmed.insert(id.into(), now);
        }
        drop(inner);
        self.wake.notify_one();
    }

    /// The user has seen it on the computer at that time.
    pub fn confirm_until(&self, id: &str, at: i64) {
        self.inner.lock().unwrap().confirm_until(id, at);
        self.wake.notify_one();
    }

    /// For the computer: everything that is known.
    pub fn tell(&self) -> Vec<Told> {
        let inner = self.inner.lock().unwrap();
        let active = inner.config.entries.iter().filter(|it| !it.paused);
        let active = active.filter(|it| self.programs || !it.check.needs_program());
        let known = active.filter_map(|entry| {
            Some(Told {
                id: entry.id.clone(),
                track: inner.tracks.get(&entry.id)?.clone(),
                reading: inner.logs.get(&entry.id).cloned(),
            })
        });
        known.collect()
    }

    /// The kinds of checks that this device can carry out.
    pub fn kinds(&self, config: &Config) -> BTreeSet<String> {
        let able = |it: &&Entry| self.programs || !it.check.needs_program();
        let able = config.entries.iter().filter(able);
        able.map(|it| it.check.kind().into()).collect()
    }

    /// NuskuBoard has called. `same` says whether both have the same entries, `kinds` what it can check.
    pub fn hear(
        &self,
        same: bool,
        kinds: BTreeSet<String>,
        told: Vec<Told>,
        now: i64,
        news: &mut News,
    ) {
        let mut inner = self.inner.lock().unwrap();
        inner.heard = Some(now);
        if same {
            let current = inner.board.take().filter(|it| it.until > now);
            let mut board = current.unwrap_or_else(|| Board {
                until: now,
                run: fresh(now),
                missed: false,
                kinds: BTreeSet::new(),
                wanted: BTreeMap::new(),
            });
            if std::mem::take(&mut board.missed) {
                board.run = fresh(now);
            }
            board.until = now + SILENCE;
            board.kinds = kinds;
            inner.board = Some(board);
            for it in told {
                news.newer.extend(inner.follow(it, now));
            }
        }
        let Some(board) = &mut inner.board else {
            return;
        };
        board.missed |= !same;
        news.run = board.run;
        // Until the board has answered. An answer to it may get lost.
        let wanted = board.wanted.iter();
        news.check = wanted.map(|(id, number)| (id.clone(), *number)).collect();
        let confirmed = inner.confirmed.iter();
        news.confirmed = confirmed.map(|(id, at)| (id.clone(), *at)).collect();
    }

    /// On the board: what the computer found while the board was silent.
    pub fn follow(&self, told: Vec<Told>) {
        let mut inner = self.inner.lock().unwrap();
        for it in told {
            inner.follow(it, now());
        }
        drop(inner);
        self.wake.notify_one();
    }

    /// Why the other device was turned away.
    pub fn note_refusal(&self, why: String) {
        let mut inner = self.inner.lock().unwrap();
        let now = now();
        // Anybody in the network can cause it, and the file is small.
        let recent = |at: &i64| (now - at).abs() < REFUSAL_NOTED;
        inner.refusals.retain(|_, at| recent(at));
        if !inner.refusals.contains_key(&why) {
            log::note(&format!("a call was refused: {why}"));
            inner.refusals.insert(why.clone(), now);
        }
        inner.refused = Some((why, now));
    }

    pub fn note_adopted(&self) {
        self.inner.lock().unwrap().adopted = Some(now());
    }

    /// When the configuration of the other device was taken over, since the start.
    pub fn adopted(&self) -> Option<i64> {
        self.inner.lock().unwrap().adopted
    }

    /// On the board: how the last call went. None without a computer.
    pub fn note_line(&self, line: Option<Line>) {
        self.inner.lock().unwrap().line = line;
        self.wake.notify_one();
    }

    #[cfg(test)]
    pub fn note_outcome(&self, id: &str, outcome: Outcome) {
        let mut inner = self.inner.lock().unwrap();
        let track = inner.tracks.entry(id.into()).or_insert(Track::new(1));
        track.apply(outcome, 2, 2);
    }

    /// The charts behind an entry for the last `span` seconds.
    pub async fn dashboard(&self, id: &str, span: i64) -> Result<Dashboard, String> {
        let context = Context::new(self.config());
        let entry = context.config.entries.iter().find(|it| it.id == id);
        let link = entry.map_or("", |it| it.dashboard.as_str());
        let (instance, address) = dashboard::address(link, &context.config.grafana)?;
        let (instance, token) = self.grafana(&instance.id, &context).await?;
        dashboard::load(&address, instance, token.as_deref(), span, now() / 1000).await
    }

    /// The address of those charts in Grafana.
    pub fn dashboard_link(&self, id: &str, span: i64) -> Option<String> {
        let config = self.config();
        let entry = config.entries.iter().find(|it| it.id == id)?;
        dashboard::page(&entry.dashboard, &config.grafana, span)
    }

    pub fn mute(&self, until: Option<i64>) {
        self.inner.lock().unwrap().notices.mute(until);
    }

    pub fn status(&self) -> Status {
        let mut inner = self.inner.lock().unwrap();
        inner.notices.is_muted(now());
        let entries: Vec<EntryStatus> = inner
            .config
            .entries
            .iter()
            .map(|entry| inner.status_of(entry))
            .collect();
        Status {
            overall: State::worst(entries.iter().map(|it| it.state)),
            entries,
            muted_until: inner.notices.muted_until,
            problem: inner.problem.clone(),
            board: inner
                .config
                .settings
                .remote
                .then(|| inner.hears_board(now())),
            line: inner.line(now()),
        }
    }

    /// The address behind an entry or one of its details.
    pub fn link(&self, id: &str, detail: Option<usize>) -> Option<String> {
        let inner = self.inner.lock().unwrap();
        let entry = inner.config.entries.iter().find(|it| it.id == id)?;
        match detail {
            None => inner.link_of(entry),
            Some(index) => {
                let outcome = inner.tracks.get(id)?.last.as_ref()?;
                let link = outcome.details.get(index)?.link.clone()?;
                inner.is_own(entry, &link).then_some(link)
            }
        }
    }

    /// The log behind an entry or one of its workloads, and for how many seconds something has been wrong.
    pub fn log(&self, id: &str, detail: Option<usize>) -> Option<(Log, Option<i64>)> {
        let inner = self.inner.lock().unwrap();
        let entry = inner.config.entries.iter().find(|it| it.id == id)?;
        let track = inner.tracks.get(id);
        let seconds = track
            .filter(|it| matches!(it.state, State::Down | State::Warning))
            .map(|it| (now() - it.since) / 1000 + 1);
        let workload = || {
            let Check::Workloads {
                context, namespace, ..
            } = &entry.check
            else {
                return None;
            };
            let details = &track?.last.as_ref()?.details;
            let only = (details.len() == 1).then_some(0);
            Some(Log::Workload {
                context: context.clone(),
                namespace: namespace.clone(),
                workload: details.get(detail.or(only)?)?.workload.clone()?,
            })
        };
        let configured = || entry.log.clone().filter(|_| detail.is_none());
        Some((configured().or_else(workload)?, seconds))
    }

    /// Looks for something to do until the app ends. `publish` runs after every change, `tell` for every message.
    pub async fn run(
        self: Arc<Self>,
        publish: impl Fn() + Clone + Send + Sync + 'static,
        tell: impl Fn(&str, &str),
    ) {
        let mut line = None;
        loop {
            // Nothing else may tell that the other device is silent.
            let current = self.inner.lock().unwrap().line(now());
            if line != current {
                let connected = |line: &Option<Line>| line.as_ref().map(|it| it.connected);
                if connected(&line) != connected(&current) {
                    let text = match connected(&current) {
                        None => "not set up",
                        Some(true) => "connected",
                        Some(false) => "broken",
                    };
                    log::note(&format!("line to the other device: {text}"));
                }
                line = current;
                publish();
            }
            self.write_notes(now()).await;
            let (due, messages) = self.look(now());
            for (title, text) in &messages {
                tell(title, text);
            }
            for job in due {
                let (monitor, publish) = (self.clone(), publish.clone());
                tokio::spawn(async move {
                    publish();
                    let (outcomes, access) = monitor
                        .ask(&job.entries, &job.context, job.unreachable)
                        .await;
                    monitor.finish(job, outcomes, access, now());
                    publish();
                });
            }
            let _ = tokio::time::timeout(Duration::from_secs(1), self.wake.notified()).await;
        }
    }

    /// The sources whose time has come, each with its entries. They count as running from here on.
    fn look(&self, now: i64) -> (Vec<Job>, Vec<(String, String)>) {
        let mut inner = self.inner.lock().unwrap();
        let slept = inner.last_look > 0 && now - inner.last_look > SLEPT;
        let set_back = inner.last_look - now > SLEPT;
        if set_back {
            // Otherwise nothing would happen until the clock is where it was before.
            for source in inner.sources.values_mut() {
                source.due = source.due.min(now);
            }
            if let Some(board) = &mut inner.board {
                board.until = board.until.min(now + SOON);
            }
            for reading in inner.logs.values_mut() {
                // Otherwise nothing would count until then.
                reading.to = reading.to.min(now);
                reading.confirmed = reading.confirmed.map(|it| it.min(now));
            }
        }
        if slept {
            for track in inner.tracks.values_mut() {
                track.forget_failures();
            }
            for source in inner.sources.values_mut() {
                source.due = now + WAKE_UP;
            }
            let last = inner.last_look;
            if let Some(board) = inner.board.as_mut().filter(|it| it.until > last) {
                board.until = now + SOON;
            }
        }

        inner.last_look = now;

        let mut groups: HashMap<String, Vec<Entry>> = HashMap::new();
        let active = inner.config.entries.iter().filter(|entry| !entry.paused);
        for entry in active.filter(|entry| !inner.is_covered(entry, now)) {
            groups
                .entry(source_of(entry))
                .or_default()
                .push(entry.clone());
        }
        let context = Context::new(inner.config.clone());
        let mut due = Vec::new();
        for (key, entries) in groups {
            let run = inner.runs + 1;
            let source = inner.sources.entry(key.clone()).or_default();
            if source.run.is_some() || source.blocked || source.due > now {
                continue;
            }
            source.run = Some(run);
            let unreachable = source.unreachable;
            inner.runs = run;
            due.push(Job {
                run,
                key,
                entries,
                context: context.clone(),
                unreachable,
            });
        }
        let mut messages = inner.notices.take(now);
        if !inner.config.settings.notifications {
            messages.clear();
        }
        (due, messages)
    }

    fn finish(&self, job: Job, outcomes: Vec<Outcome>, access: Access, now: i64) {
        let mut inner = self.inner.lock().unwrap();
        // The configuration may have changed while the check was running. Then another one has been started since.
        let source = inner.sources.get(&job.key);
        if source.is_none_or(|it| it.run != Some(job.run)) {
            return;
        }
        let threshold = inner.config.settings.failures;
        let general = inner.config.settings.interval;
        let hold = match inner.config.settings.hold {
            0 => i64::MAX,
            minutes => i64::try_from(minutes.saturating_mul(60_000)).unwrap_or(i64::MAX),
        };
        if outcomes.iter().any(|it| it.read_to.is_some()) {
            inner.note_due.get_or_insert(now + NOTE);
        }
        let mut unconfirmed = false;
        let mut interval = u64::MAX;
        for (entry, outcome) in job.entries.into_iter().zip(outcomes) {
            let outcome = outcome.limited();
            interval = interval.min(entry.interval.unwrap_or(general));
            let name = entry.title();
            let outcome = match outcome.read_to {
                Some(to) => inner
                    .logs
                    .entry(entry.id.clone())
                    .or_default()
                    .read(to, outcome, now, hold),
                None => outcome,
            };
            let message = outcome.message.clone();
            let track = inner.tracks.entry(entry.id);
            let track = track.or_insert_with(|| Track::new(now));
            let notice = track.apply(outcome, now, threshold);
            unconfirmed |= track.is_unconfirmed();
            if let Some(notice) = notice {
                inner.notices.add(notice, &name, &message, now);
            }
        }
        let regular = i64::try_from(interval.saturating_mul(1000)).unwrap_or(i64::MAX);
        let wait = if unconfirmed {
            regular.min(RECHECK)
        } else {
            regular
        };
        if let Some(source) = inner.sources.get_mut(&job.key) {
            let again = std::mem::take(&mut source.again);
            source.due = if again { now } else { now.saturating_add(wait) };
            source.run = None;
            source.blocked = access == Access::Blocked && !again;
            source.unreachable = access == Access::Unreachable;
        }
    }
}

impl EntryStatus {
    pub fn state(&self) -> State {
        self.state
    }
}

/// A number that no other run has had.
fn fresh(now: i64) -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = now.unsigned_abs().max(1);
    let last = LAST.fetch_max(now, Ordering::Relaxed);
    if now > last {
        now
    } else {
        LAST.fetch_add(1, Ordering::Relaxed) + 1
    }
}

impl Inner {
    fn line(&self, now: i64) -> Option<Line> {
        if !self.config.settings.remote {
            return self.line.clone();
        }
        // The clock may have been set back.
        let recent = |at: i64| (now - at).abs() < QUIET;
        let connected = self.heard.is_some_and(recent);
        let refused = self.refused.as_ref();
        let refused = refused.filter(|(_, at)| !connected && (now - at).abs() < REFUSAL);
        Some(Line {
            connected,
            problem: refused.map(|(why, _)| why.clone()),
        })
    }

    fn hears_board(&self, now: i64) -> bool {
        self.board.as_ref().is_some_and(|it| it.until > now)
    }

    /// Whether NuskuBoard checks it at the moment.
    fn is_covered(&self, entry: &Entry, now: i64) -> bool {
        let able = |it: &Board| it.kinds.contains(entry.check.kind());
        self.hears_board(now) && self.board.as_ref().is_some_and(able)
    }

    /// The user has seen what a log said up to `at`.
    fn confirm(&mut self, id: &str, at: i64) -> bool {
        let entry = self.config.entries.iter().find(|it| it.id == id);
        let Some(key) = entry.map(source_of) else {
            return false;
        };
        let Some(reading) = self.logs.get_mut(id) else {
            return false;
        };
        reading.found = None;
        reading.confirmed = Some(at);
        self.note_due = Some(0);
        if let Some(track) = self.tracks.get_mut(id) {
            track.confirm(t("Bestätigt", "Confirmed"), at);
        }
        // A check that is under way still counts the old lines.
        let source = self.sources.entry(key).or_default();
        source.run = None;
        source.due = 0;
        true
    }

    /// The same, but seen on the other device. What has come since then stays.
    fn confirm_until(&mut self, id: &str, at: i64) {
        let Some(reading) = self.logs.get_mut(id) else {
            return;
        };
        if reading.confirmed.is_some_and(|it| it >= at) {
            return;
        }
        let newer = |(found, _): &(Outcome, i64)| found.at.is_some_and(|it| it > at);
        if reading.found.as_ref().is_some_and(newer) {
            reading.confirmed = Some(at);
            self.note_due = Some(0);
        } else {
            self.confirm(id, at);
        }
    }

    /// Takes over what the other device knows about an entry, or answers with what is known here since then.
    fn follow(&mut self, told: Told, now: i64) -> Option<Told> {
        let entry = self.config.entries.iter().find(|it| it.id == told.id)?;
        // On the computer, only what the board is there for.
        if self.config.settings.remote && !self.is_covered(entry, now) {
            return None;
        }
        let (id, name) = (told.id, entry.title());
        let (mut track, mut reading) = (told.track, told.reading);
        let checked = self.tracks.get(&id).and_then(|it| it.checked);
        if checked > track.checked {
            if let Some(at) = reading.and_then(|it| it.confirmed) {
                self.confirm_until(&id, at);
            }
            return Some(Told {
                track: self.tracks.get(&id)?.clone(),
                reading: self.logs.get(&id).cloned(),
                id,
            });
        }
        let mut seen = false;
        if let Some(reading) = &mut reading {
            let at = self.confirmed.get(&id);
            if at.is_some_and(|at| reading.confirmed.is_none_or(|it| it + 2 * SLACK < *at)) {
                // It tells again as soon as it knows what the user has seen.
                return None;
            }
            self.confirmed.remove(&id);
            if let Some(own) = self.logs.get(&id) {
                seen = reading.confirmed > own.confirmed;
                let confirmed = reading.confirmed.max(own.confirmed);
                let failed = track.last.as_ref().is_none_or(|it| it.read_to.is_none());
                if failed && own.to > reading.to {
                    *reading = own.clone();
                }
                reading.confirmed = confirmed;
            }
        }
        if let Some(reading) = reading {
            self.logs.insert(id.clone(), reading);
            self.note_due.get_or_insert(now + NOTE);
        }
        if checked < track.checked {
            if let Some(board) = &mut self.board {
                board.wanted.remove(&id);
            }
        }
        // It may have been told before this device slept.
        track.checked = track.checked.map(|it| it.min(now));
        let last = track.last.as_ref();
        let message = last.map(|it| it.message.clone()).unwrap_or_default();
        let own = self.tracks.entry(id).or_insert_with(|| Track::new(now));
        if seen {
            own.settle();
        }
        if let Some(notice) = own.follow(track) {
            self.notices.add(notice, &name, &message, now);
        }
        None
    }

    fn status_of(&self, entry: &Entry) -> EntryStatus {
        let track = self.tracks.get(&entry.id);
        let source = self.sources.get(&source_of(entry));
        let state = match track {
            _ if entry.paused => State::Paused,
            Some(track) => track.state,
            None => State::Unknown,
        };
        let outcome = track.and_then(|it| it.last.clone());
        let only_workload = outcome
            .as_ref()
            .is_some_and(|it| matches!(it.details.as_slice(), [only] if only.workload.is_some()));
        EntryStatus {
            id: entry.id.clone(),
            name: entry.name.clone(),
            group: entry.group.clone(),
            system: entry.system.clone(),
            symbol: entry.symbol.clone(),
            kind: entry.check.kind(),
            state,
            since: track.map_or(0, |it| it.since),
            checked: track.and_then(|it| it.checked),
            checking: !entry.paused
                && (source.is_some_and(|it| it.run.is_some()) || self.is_asked(entry)),
            unconfirmed: track.is_some_and(Track::is_unconfirmed),
            outcome,
            link: self.link_of(entry),
            has_log: entry.log.is_some() || only_workload || matches!(entry.check, Check::Loki(_)),
            has_dashboard: !entry.dashboard.is_empty(),
            confirmable: !entry.paused
                && self
                    .logs
                    .get(&entry.id)
                    .is_some_and(|it| it.found.is_some()),
            off: matches!(&entry.check, Check::Http(http) if http.off),
        }
    }

    /// Whether the board still has to answer.
    fn is_asked(&self, entry: &Entry) -> bool {
        let asked = |it: &Board| it.wanted.contains_key(&entry.id);
        self.is_covered(entry, now()) && self.board.as_ref().is_some_and(asked)
    }

    /// What the other device tells may only lead to the Grafana of the entry.
    fn is_own(&self, entry: &Entry, link: &str) -> bool {
        let (Check::Grafana { instance, .. } | Check::Loki(Loki { instance, .. })) = &entry.check
        else {
            return false;
        };
        let instance = self.config.instance(instance);
        instance.is_some_and(|it| origin(&it.url) == origin(link))
    }

    fn link_of(&self, entry: &Entry) -> Option<String> {
        if !entry.link.is_empty() {
            return Some(entry.link.clone());
        }
        let grafana = |instance: &str| {
            let instance = self.config.instance(instance)?;
            Some(instance.url.trim_end_matches('/').to_string())
        };
        match &entry.check {
            Check::Http(http) => Some(http.url.clone()),
            Check::Grafana { instance, .. } => Some(grafana(instance)? + "/alerting/list"),
            Check::Loki(loki) => {
                let last = self.tracks.get(&entry.id).and_then(|it| it.last.as_ref());
                // Without an answer yet, the data source is not known.
                let known = last.and_then(|it| it.link.clone());
                let known = known.filter(|it| self.is_own(entry, it));
                known.or_else(|| Some(grafana(&loki.instance)? + "/explore"))
            }
            _ => None,
        }
    }
}

fn source_of(entry: &Entry) -> String {
    match &entry.check {
        Check::Workloads {
            context, namespace, ..
        } => format!("kube:{context}\n{namespace}"),
        Check::Grafana { instance, .. } => format!("grafana:{instance}"),
        _ => format!("check:{}", entry.id),
    }
}

pub async fn blocking<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> T {
    match tokio::task::spawn_blocking(task).await {
        Ok(result) => result,
        Err(error) => panic!("{error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::entry;
    use serde_json::json;

    fn monitor(entries: Vec<Entry>) -> Monitor {
        let config = Config {
            entries,
            ..Config::default()
        };
        Monitor::new(Ok(config), Secrets::new(true))
    }

    #[test]
    fn a_log_check_links_to_its_lines() {
        let loki = json!({ "type": "loki", "instance": "g", "source": "", "query": "{a=\"b\"}", "minutes": 5, "warning": 1, "down": 0 });
        let mut own = entry("own", loki.clone());
        own.link = "https://own.example.com".into();
        let monitor = monitor(vec![entry("a", loki), own]);
        monitor.inner.lock().unwrap().config.grafana = vec![crate::config::Grafana {
            id: "g".into(),
            name: "g".into(),
            url: "https://g.example.com/".into(),
        }];
        let link = |id| monitor.link(id, None).unwrap();
        assert_eq!(link("a"), "https://g.example.com/explore");
        let mut track = Track::new(0);
        let mut outcome = Outcome::new(State::Ok, "");
        outcome.link = Some("https://g.example.com/explore?panes=1".into());
        track.last = Some(outcome);
        monitor
            .inner
            .lock()
            .unwrap()
            .tracks
            .insert("a".into(), track);
        assert_eq!(link("a"), "https://g.example.com/explore?panes=1");
        assert_eq!(link("own"), "https://own.example.com");
    }

    fn ping(id: &str) -> Entry {
        entry(id, json!({ "type": "ping", "host": id }))
    }

    fn workloads(id: &str, namespace: &str) -> Entry {
        entry(
            id,
            json!({ "type": "workloads", "context": "c", "namespace": namespace }),
        )
    }

    fn finish(monitor: &Monitor, state: State, now: i64) {
        for job in monitor.look(now).0 {
            let outcomes = vec![Outcome::new(state, "x"); job.entries.len()];
            monitor.finish(job, outcomes, Access::Open, now);
        }
    }

    #[tokio::test]
    async fn says_what_a_device_without_programs_cannot_check() {
        let monitor = monitor(vec![]).without_programs();
        let outcome = monitor
            .try_out(workloads("a", "n"), Config::default())
            .await;
        assert_eq!(
            (outcome.state, outcome.message.as_str()),
            (State::Unknown, "Not possible on this device")
        );
    }

    #[test]
    fn checks_by_itself_only_while_the_board_is_silent() {
        let monitor = monitor(vec![ping("a"), workloads("b", "n")]);
        monitor.inner.lock().unwrap().config.settings.remote = true;
        let now = now();
        let hear = |same, now| {
            let mut news = News::default();
            let kinds = ["ping".to_string()].into();
            monitor.hear(same, kinds, vec![], now, &mut news);
            news
        };
        let keys = |now| {
            let jobs = monitor.look(now).0;
            let keys: Vec<_> = jobs.iter().map(|it| it.entries[0].id.clone()).collect();
            for job in jobs {
                monitor.finish(job, vec![Outcome::new(State::Ok, "")], Access::Open, 0);
            }
            keys
        };
        let connected = || monitor.status().line.unwrap().connected;
        assert!(!connected());
        assert_eq!(hear(false, now).run, 0);
        assert!(connected());
        assert!(
            !monitor
                .inner
                .lock()
                .unwrap()
                .line(now + QUIET)
                .unwrap()
                .connected
        );
        let run = hear(true, now).run;
        assert!(run > 0);
        // The board cannot start kubectl.
        assert_eq!(keys(now), ["b"]);
        monitor.check_now(Some("a"));
        assert!(monitor.status().entries[0].checking);
        let wanted = hear(true, now).check;
        assert_eq!(wanted[0].0, "a");
        // The answer may get lost.
        assert_eq!(hear(true, now).check, wanted);
        for at in (1000..SILENCE).step_by(10_000) {
            assert_eq!(keys(now + at), ["b"]);
        }
        let mut both = keys(now + SILENCE);
        both.sort();
        assert_eq!(both, ["a", "b"]);
        assert_ne!(hear(true, now + SILENCE).run, run);
    }

    fn told(monitor: &Monitor, id: &str) -> Told {
        let told = monitor.tell().into_iter().find(|it| it.id == id);
        told.unwrap()
    }

    fn outcome(state: State, read_to: i64) -> Outcome {
        let mut outcome = Outcome::new(state, "x");
        (outcome.certain, outcome.read_to) = (true, Some(read_to));
        outcome
    }

    /// A computer whose board checks logs, and one check of its entry "a" on each.
    fn devices() -> (Monitor, Monitor) {
        let loki = json!({ "type": "loki", "instance": "g", "source": "", "query": "{a=\"b\"}", "minutes": 5, "warning": 1, "down": 1 });
        let device = || monitor(vec![entry("a", loki.clone())]);
        let (board, computer) = (device(), device());
        computer.inner.lock().unwrap().config.settings.remote = true;
        (board, computer)
    }

    fn checked(monitor: &Monitor, state: State, now: i64) {
        monitor.check_now(None);
        monitor.inner.lock().unwrap().last_look = now;
        let job = monitor.look(now).0.remove(0);
        monitor.finish(job, vec![outcome(state, now)], Access::Open, now);
    }

    fn call(board: &Monitor, computer: &Monitor, now: i64) -> News {
        let mut news = News::default();
        let kinds = ["loki".to_string()].into();
        computer.hear(true, kinds, board.tell(), now, &mut news);
        news
    }

    fn messages(monitor: &Monitor, now: i64) -> usize {
        // They are collected for a moment.
        monitor
            .inner
            .lock()
            .unwrap()
            .notices
            .take(now + 60_000)
            .len()
    }

    #[test]
    fn a_board_that_comes_back_learns_what_it_missed() {
        let (board, computer) = devices();
        let start = now() - 3_600_000;
        checked(&board, State::Ok, start);
        call(&board, &computer, start);
        let later = start + 1_800_000;
        checked(&computer, State::Down, later);
        assert_eq!(messages(&computer, later), 1);
        let news = call(&board, &computer, later + 1_000);
        assert_eq!(computer.status().entries[0].state, State::Down);
        assert_eq!(messages(&computer, later + 1_000), 0);
        board.follow(news.newer);
        assert_eq!(told(&board, "a"), told(&computer, "a"));
        assert!(call(&board, &computer, later + 2_000).newer.is_empty());
    }

    #[test]
    fn what_was_seen_on_the_board_is_no_recovery() {
        let (board, computer) = devices();
        let start = now() - 10_000;
        checked(&board, State::Down, start);
        call(&board, &computer, start);
        assert_eq!(messages(&computer, start), 1);
        board.confirm("a");
        call(&board, &computer, start + 1_000);
        assert_eq!(computer.status().entries[0].state, State::Ok);
        assert_eq!(messages(&computer, start + 1_000), 0);
    }

    #[test]
    fn a_new_configuration_at_the_start_keeps_what_was_read() {
        let (board, _) = devices();
        let reading = Reading {
            to: 5,
            ..Reading::default()
        };
        board.inner.lock().unwrap().logs.insert("a".into(), reading);
        board.replace(board.config());
        assert_eq!(board.read_to("a").0, Some(5));
    }

    #[test]
    fn only_the_board_s_kinds_come_from_it() {
        let (board, computer) = devices();
        let start = now() - 10_000;
        checked(&board, State::Down, start);
        let mut news = News::default();
        computer.hear(true, BTreeSet::new(), board.tell(), start, &mut news);
        assert_eq!(computer.status().entries[0].state, State::Unknown);
    }

    #[test]
    fn does_not_wait_for_a_silent_board_after_the_clock_was_set_back() {
        let (board, computer) = devices();
        let start = now();
        call(&board, &computer, start);
        computer.look(start);
        let back = start - 3_600_000;
        assert!(computer.look(back).0.is_empty());
        // One look after another, or it would count as sleep.
        let looks = (1..=3).map(|it| computer.look(back + it * SOON / 3).0.len());
        assert_eq!(looks.sum::<usize>(), 1);
    }

    #[test]
    fn the_pages_know_every_field() {
        let detail = |link: Option<&str>| crate::state::Detail {
            name: "a".into(),
            state: State::Down,
            message: "b".into(),
            link: link.map(Into::into),
            workload: link.map(Into::into),
        };
        let entry = |state, full: bool| EntryStatus {
            id: "a".into(),
            name: "b".into(),
            group: "c".into(),
            system: "d".into(),
            symbol: "e".into(),
            kind: "http",
            state,
            since: 1,
            checked: full.then_some(2),
            checking: false,
            unconfirmed: true,
            outcome: full.then(|| Outcome {
                latency_ms: Some(3),
                details: vec![detail(None), detail(Some("x"))],
                at: Some(4),
                link: Some("y".into()),
                read_to: Some(5),
                ..Outcome::new(state, "z")
            }),
            link: full.then(|| "f".into()),
            has_log: false,
            has_dashboard: true,
            confirmable: false,
            off: true,
        };
        let states = [
            State::Ok,
            State::Warning,
            State::Down,
            State::Unknown,
            State::Paused,
        ];
        let status = |full: bool| Status {
            overall: State::Ok,
            entries: states.iter().map(|it| entry(*it, full)).collect(),
            muted_until: full.then_some(6),
            problem: full.then(|| "g".into()),
            board: full.then_some(true),
            line: full.then(|| Line {
                connected: false,
                problem: Some("h".into()),
            }),
        };
        crate::tests::sample("Status", &[status(true), status(false)]);
    }

    #[test]
    fn what_was_seen_on_the_computer_is_not_shown_again() {
        let loki = json!({ "type": "loki", "instance": "g", "source": "", "query": "{a=\"b\"}", "minutes": 5, "warning": 1, "down": 0 });
        let (board, computer) = (
            monitor(vec![entry("a", loki.clone())]),
            monitor(vec![entry("a", loki)]),
        );
        computer.inner.lock().unwrap().config.settings.remote = true;
        let start = now() - 10_000;
        let talk = || {
            let mut news = News::default();
            let kinds = ["loki".to_string()].into();
            computer.hear(true, kinds, board.tell(), now(), &mut news);
            for (id, at) in &news.confirmed {
                board.confirm_until(id, *at);
            }
        };
        let mut found = Outcome::new(State::Warning, "x");
        found.read_to = Some(start);
        let job = board.look(start).0.remove(0);
        board.finish(job, vec![found], Access::Open, start);
        talk();
        assert!(computer.status().entries[0].confirmable);
        computer.confirm("a");
        talk();
        assert!(!computer.status().entries[0].confirmable);
        assert!(!board.status().entries[0].confirmable);
        talk();
        assert_eq!(computer.status().entries[0].state, State::Ok);
        assert!(computer.inner.lock().unwrap().confirmed.is_empty());
    }

    #[test]
    fn asks_each_source_once_for_all_its_entries() {
        let monitor = monitor(vec![
            workloads("a", "n"),
            workloads("b", "n"),
            workloads("c", "other"),
            ping("d"),
        ]);
        let mut sizes: Vec<_> = monitor
            .look(1)
            .0
            .iter()
            .map(|it| it.entries.len())
            .collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 1, 2]);
        // They are running now.
        assert!(monitor.look(2).0.is_empty());
    }

    #[test]
    fn looks_again_soon_after_a_failure_and_later_otherwise() {
        let monitor = monitor(vec![ping("a")]);
        finish(&monitor, State::Ok, 1_000);
        assert!(monitor.look(15_000).0.is_empty());
        assert!(monitor.look(30_000).0.is_empty());
        assert!(monitor.look(45_000).0.is_empty());
        finish(&monitor, State::Down, 61_000);
        assert_eq!(monitor.status().overall, State::Ok);
        assert!(monitor.status().entries[0].unconfirmed);
        assert!(monitor.look(70_000).0.is_empty());
        finish(&monitor, State::Down, 71_000);
        let status = monitor.status();
        assert_eq!(
            (status.overall, status.entries[0].since),
            (State::Down, 61_000)
        );
        assert_eq!(monitor.look(75_000).1.len(), 1);
    }

    #[test]
    fn gives_the_network_time_after_sleep() {
        let monitor = monitor(vec![ping("a")]);
        finish(&monitor, State::Ok, 1_000);
        assert!(monitor.look(9_000_000).0.is_empty());
        assert_eq!(monitor.look(9_005_000).0.len(), 1);
    }

    #[test]
    fn leaves_a_cluster_alone_until_the_user_asks() {
        let monitor = monitor(vec![workloads("a", "n")]);
        let job = monitor.look(1).0.remove(0);
        let outcome = Outcome::new(State::Unknown, "sign in");
        monitor.finish(job, vec![outcome], Access::Blocked, 1);
        assert!(monitor.look(15_000).0.is_empty());
        for now in (30_000..200_000).step_by(15_000) {
            assert!(monitor.look(now).0.is_empty());
        }
        monitor.check_now(Some("a"));
        assert_eq!(monitor.look(200_001).0.len(), 1);
    }

    #[test]
    fn drops_the_result_of_an_entry_that_changed() {
        let monitor = monitor(vec![ping("a"), ping("b")]);
        let due = monitor.look(1).0;
        let mut config = monitor.config();
        config.entries[0].check = ping("new").check;
        config.entries[1].paused = true;
        monitor.replace(config);
        for job in due {
            monitor.finish(job, vec![Outcome::new(State::Ok, "")], Access::Open, 2);
        }
        let states: Vec<_> = monitor.status().entries.iter().map(|it| it.state).collect();
        assert_eq!(states, [State::Unknown, State::Paused]);
        assert_eq!(monitor.look(3).0.len(), 1);
    }

    #[test]
    fn an_old_result_does_not_replace_a_newer_one() {
        let monitor = monitor(vec![workloads("a", "n")]);
        let old = monitor.look(1).0.remove(0);
        // Such as with another kubeconfig: the entry itself stays the same.
        monitor.replace(monitor.config());
        finish(&monitor, State::Ok, 2);
        monitor.finish(
            old,
            vec![Outcome::new(State::Unknown, "old")],
            Access::Blocked,
            3,
        );
        assert_eq!(monitor.status().overall, State::Ok);
        assert_eq!(monitor.look(61_000).0.len(), 0);
        assert_eq!(monitor.look(80_000).0.len(), 1);
    }

    #[test]
    fn a_wish_during_a_check_leads_to_another_one() {
        let monitor = monitor(vec![workloads("a", "n")]);
        let job = monitor.look(1).0.remove(0);
        monitor.check_now(None);
        assert!(monitor.look(2).0.is_empty());
        monitor.finish(
            job,
            vec![Outcome::new(State::Unknown, "sign in")],
            Access::Blocked,
            3,
        );
        assert_eq!(monitor.look(4).0.len(), 1);
    }

    #[test]
    fn looks_again_at_a_cluster_without_an_answer() {
        let monitor = monitor(vec![workloads("a", "n")]);
        let job = monitor.look(1).0.remove(0);
        assert!(!job.unreachable);
        let outcome = Outcome::new(State::Unknown, "no answer");
        monitor.finish(job, vec![outcome], Access::Unreachable, 1);
        // Every 15 seconds, because a longer gap looks like sleep.
        let mut looks = (15_000..90_000).step_by(15_000);
        let job = looks.find_map(|now| monitor.look(now).0.pop());
        assert!(job.expect("another look").unreachable);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn asks_for_no_sign_in_while_the_cluster_is_away() {
        let kubectl = crate::kubectl::tests::script(
            "away",
            r#"case "$1" in config) echo '{"clusters":[{"cluster":{"server":"https://127.0.0.1:1"}}]}';;
*) echo x >> "$0.calls"; echo 'getting credentials: exec failed' >&2; exit 1;; esac"#,
        );
        let calls = format!("{}.calls", kubectl.program);
        let mut config = Config::default();
        config.settings.kubectl = kubectl.program.clone();
        let monitor = monitor(vec![]);
        let (entries, context) = ([workloads("a", "n")], Context::new(config));
        let (_, access) = monitor.ask(&entries, &context, false).await;
        assert_eq!(access, Access::Unreachable);
        let (_, access) = monitor.ask(&entries, &context, true).await;
        assert_eq!(access, Access::Unreachable);
        assert_eq!(std::fs::read_to_string(calls).unwrap(), "x\n");
        crate::kubectl::tests::remove(&kubectl);
    }

    #[test]
    fn a_clock_that_is_set_back_does_not_stop_the_checks() {
        let monitor = monitor(vec![ping("a")]);
        finish(&monitor, State::Ok, 9_000_000);
        assert_eq!(monitor.look(1_000_000).0.len(), 1);
    }

    #[test]
    fn what_a_log_said_stays_until_it_is_confirmed_or_old() {
        let monitor = monitor(vec![ping("a")]);
        let hold = 60 * 60_000;
        let read = |state: State, at: Option<i64>, now: i64| {
            let mut outcome = Outcome::new(state, "");
            (outcome.at, outcome.read_to) = (at, Some(now));
            // As the check of a log says it.
            outcome.certain = true;
            monitor.inner.lock().unwrap().sources.clear();
            monitor.inner.lock().unwrap().last_look = 0;
            let job = monitor.look(now).0.remove(0);
            monitor.finish(job, vec![outcome], Access::Open, now);
            monitor.status().overall
        };
        assert_eq!(read(State::Ok, None, 1_000), State::Ok);
        assert_eq!(read(State::Warning, Some(5_000), 10_000), State::Warning);
        assert_eq!(monitor.read_to("a"), (Some(10_000), None));
        assert_eq!(read(State::Ok, None, 15_000), State::Warning);
        // Another look does not mean that it was seen.
        monitor.check_now(Some("a"));
        assert_eq!(read(State::Ok, None, 16_000), State::Warning);
        monitor.inner.lock().unwrap().confirm("a", 16_500);
        let status = monitor.status();
        assert_eq!(status.overall, State::Ok);
        assert!(!status.entries[0].confirmable);
        assert_eq!(monitor.read_to("a"), (Some(16_000), Some(16_500)));
        assert_eq!(read(State::Ok, None, 17_000), State::Ok);

        assert_eq!(read(State::Down, None, 18_000), State::Down);
        assert!(monitor.status().entries[0].confirmable);
        // Something less bad does not hide it, and it says when it was.
        assert_eq!(read(State::Warning, None, 19_000), State::Down);
        assert_eq!(read(State::Ok, None, 20_000), State::Down);
        let last = monitor.inner.lock().unwrap().tracks["a"].last.clone();
        assert_eq!(last.unwrap().at, Some(18_000));
        assert_eq!(read(State::Unknown, None, 21_000), State::Unknown);
        assert_eq!(read(State::Ok, None, 22_000), State::Down);
        assert_eq!(read(State::Ok, None, 18_000 + hold), State::Ok);

        monitor.inner.lock().unwrap().config.settings.hold = 0;
        assert_eq!(read(State::Down, None, 30_000_000), State::Down);
        assert_eq!(read(State::Ok, None, 90_000_000_000), State::Down);
    }

    #[tokio::test]
    async fn the_next_start_goes_on_reading_where_the_last_one_stopped() {
        let path = std::env::temp_dir().join(format!("nuskuwatch-notes-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let start = || monitor(vec![ping("a"), ping("b")]).with_notes(path.clone());
        let read = |monitor: &Monitor, state: State, now: i64| {
            monitor.inner.lock().unwrap().last_look = 0;
            for job in monitor.look(now).0 {
                let mut outcome = Outcome::new(State::Ok, "");
                if job.entries[0].id == "a" {
                    outcome = Outcome::new(state, "7 lines");
                    outcome.certain = true;
                    outcome.details = vec![crate::state::Detail {
                        name: "secret line".into(),
                        state,
                        message: "secret line".into(),
                        link: None,
                        workload: None,
                    }];
                }
                outcome.read_to = Some(now);
                monitor.finish(job, vec![outcome], Access::Open, now);
            }
        };
        let first = start();
        assert_eq!(first.read_to("a"), (None, None));
        read(&first, State::Down, 1_000_000);
        // Not with every check.
        first.write_notes(1_000_000).await;
        assert!(!path.exists());
        first.write_notes(1_000_000 + NOTE).await;
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("secret line"), "{written}");

        let second = start();
        assert_eq!(second.read_to("a"), (Some(1_000_000), None));
        // What nobody has confirmed is still there, however long it was off.
        read(&second, State::Ok, now());
        assert_eq!(second.status().overall, State::Down);
        second.inner.lock().unwrap().confirm("a", 5_000_000);
        second.write_notes(0).await;

        let third = start();
        assert_eq!(third.read_to("a").1, Some(5_000_000));
        assert!(!third.status().entries[0].confirmable);
        std::fs::write(&path, "{").unwrap();
        assert_eq!(start().read_to("a"), (None, None));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_check_under_way_does_not_bring_back_what_was_confirmed() {
        let monitor = monitor(vec![ping("a")]);
        let found = |now: i64| {
            let mut outcome = Outcome::new(State::Warning, "");
            outcome.read_to = Some(now);
            vec![outcome]
        };
        let job = monitor.look(1_000).0.remove(0);
        monitor.finish(job, found(1_000), Access::Open, 1_000);
        monitor.check_now(None);
        let job = monitor.look(2_000).0.remove(0);
        monitor.inner.lock().unwrap().confirm("a", 2_500);
        monitor.finish(job, found(3_000), Access::Open, 3_000);
        assert_eq!(monitor.status().overall, State::Ok);
        // It is looked at again at once.
        assert_eq!(monitor.look(3_500).0.len(), 1);
    }

    #[test]
    fn finds_the_log_of_a_workload() {
        let monitor = monitor(vec![workloads("a", "n")]);
        assert_eq!(monitor.log("a", None), None);
        let job = monitor.look(1).0.remove(0);
        let mut outcome = Outcome::new(State::Warning, "");
        outcome.details = vec![crate::state::Detail {
            name: "shop".into(),
            state: State::Warning,
            message: String::new(),
            link: None,
            workload: Some("deployment/shop".into()),
        }];
        monitor.finish(job, vec![outcome], Access::Open, now() - 60_000);
        let (log, seconds) = monitor.log("a", None).unwrap();
        assert!(matches!(log, Log::Workload { workload, .. } if workload == "deployment/shop"));
        assert!((60..70).contains(&seconds.unwrap()));
    }
}
