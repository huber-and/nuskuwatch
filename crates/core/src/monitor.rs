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

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::checks::{grafana, http, loki, ping, tcp, tls, workloads};
use crate::config::{self, origin, Auth, Check, Config, Entry, Grafana, Log};
use crate::dashboard::{self, Dashboard};
use crate::kubectl::{Kubectl, Problem};
use crate::lang::t;
use crate::live::{Found, Tail};
use crate::notify::Notices;
use crate::remote;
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
const SOON: i64 = 15_000;
/// The board calls every few seconds. After that much silence the line counts as broken.
const QUIET: i64 = 20_000;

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
    programs: bool,
    /// What the user wants to have checked and the board does not know yet.
    wanted: BTreeSet<String>,
    /// What it knows about, but has not told yet.
    asked: BTreeSet<String>,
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

/// What a check found out about its source.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Access {
    Open,
    /// To be left alone until the user has signed in.
    Blocked,
    /// To be left alone until its server answers. kubectl could open a login window every time.
    Unreachable,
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

/// How far the log of an entry was read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    to: i64,
    /// The last thing that was wrong, and when it was seen. The log moves on, but somebody should look at it.
    found: Option<(Outcome, i64)>,
    /// The user has seen everything up to here.
    confirmed: Option<i64>,
}

/// What is written down about a log. Its lines stay where they are.
#[derive(Debug, Serialize, Deserialize)]
struct Note {
    to: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    confirmed: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    found: Option<Finding>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Finding {
    state: State,
    message: String,
    at: Option<i64>,
    link: Option<String>,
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

/// What a check needs beside the entry itself.
#[derive(Clone)]
struct Context {
    config: Config,
    kubectl: Kubectl,
}

impl Context {
    fn new(config: Config) -> Self {
        let kubectl = Kubectl {
            program: config.settings.kubectl.clone(),
            kubeconfig: config.settings.kubeconfig.clone(),
        };
        Self { config, kubectl }
    }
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

    /// Goes on reading the logs where the last run stopped, and writes down how far it gets.
    pub fn with_notes(self, path: PathBuf) -> Self {
        let notes = std::fs::read(&path).unwrap_or_default();
        // Without them, or with damaged ones, it starts afresh.
        let notes: HashMap<String, Note> = serde_json::from_slice(&notes).unwrap_or_default();
        let now = now();
        let readings = notes.into_iter().map(|(id, note)| {
            let found = note.found.map(|it| {
                let mut outcome = Outcome::new(it.state, it.message);
                outcome.certain = true;
                (outcome.at, outcome.link) = (it.at, it.link);
                // Nobody could see it in the meantime.
                (outcome, now)
            });
            let reading = Reading {
                to: note.to,
                found,
                confirmed: note.confirmed,
            };
            (id, reading)
        });
        self.inner.lock().unwrap().logs = readings.collect();
        Self {
            notes: Some(path),
            ..self
        }
    }

    /// What has to be written down now, if anything.
    fn notes_at(&self, now: i64) -> Option<HashMap<String, Note>> {
        let mut inner = self.inner.lock().unwrap();
        if self.notes.is_none() || inner.note_due.is_none_or(|due| due > now) {
            return None;
        }
        inner.note_due = None;
        let known = |id: &str| inner.config.entries.iter().any(|it| it.id == id);
        let logs = inner.logs.iter().filter(|(id, _)| known(id));
        let notes = logs.map(|(id, reading)| {
            let found = reading.found.as_ref().map(|(it, _)| Finding {
                state: it.state,
                message: it.message.clone(),
                at: it.at,
                link: it.link.clone(),
            });
            let note = Note {
                to: reading.to,
                confirmed: reading.confirmed,
                found,
            };
            (id.clone(), note)
        });
        Some(notes.collect())
    }

    async fn write_notes(&self, now: i64) {
        let (Some(path), Some(notes)) = (self.notes.clone(), self.notes_at(now)) else {
            return;
        };
        if let Err(error) = blocking(move || config::write(&path, &notes)).await {
            eprintln!("nuskuwatch: {error}");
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
        let kept: Vec<String> = inner.tracks.keys().filter(|id| same(id)).cloned().collect();
        inner.tracks.retain(|id, _| kept.contains(id));
        inner.logs.retain(|id, _| kept.contains(id));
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
            board.wanted.extend(ids);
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
        self.confirm_at(id, now());
    }

    /// The user has seen it on the computer at that time.
    pub fn confirm_until(&self, id: &str, at: i64) {
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(reading) = inner.logs.get_mut(id) else {
                return;
            };
            if reading.confirmed.is_some_and(|it| it >= at) {
                return;
            }
            let newer = |(found, _): &(Outcome, i64)| found.at.is_some_and(|it| it > at);
            if reading.found.as_ref().is_some_and(newer) {
                reading.confirmed = Some(at);
                inner.note_due = Some(0);
                return;
            }
        }
        self.confirm_at(id, at);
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

    /// NuskuBoard has called. `same` says whether both have the same entries.
    pub fn hear(&self, same: bool, programs: bool, told: Vec<Told>, now: i64, news: &mut News) {
        let mut inner = self.inner.lock().unwrap();
        inner.heard = Some(now);
        if same {
            let current = inner.board.take().filter(|it| it.until > now);
            let mut board = current.unwrap_or_else(|| Board {
                until: now,
                run: fresh(now),
                missed: false,
                programs,
                wanted: BTreeSet::new(),
                asked: BTreeSet::new(),
            });
            if std::mem::take(&mut board.missed) {
                board.run = fresh(now);
            }
            board.until = now + SILENCE;
            board.programs = programs;
            inner.board = Some(board);
            for it in told {
                inner.follow(it, now);
            }
        }
        let Some(board) = &mut inner.board else {
            return;
        };
        board.missed |= !same;
        news.run = board.run;
        news.check = std::mem::take(&mut board.wanted).into_iter().collect();
        board.asked.extend(news.check.iter().cloned());
        let confirmed = inner.confirmed.iter();
        news.confirmed = confirmed.map(|(id, at)| (id.clone(), *at)).collect();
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

    fn confirm_at(&self, id: &str, now: i64) {
        let mut inner = self.inner.lock().unwrap();
        let entry = inner.config.entries.iter().find(|it| it.id == id);
        let Some(key) = entry.map(source_of) else {
            return;
        };
        let Some(reading) = inner.logs.get_mut(id) else {
            return;
        };
        reading.found = None;
        reading.confirmed = Some(now);
        inner.note_due = Some(0);
        inner.confirmed.insert(id.into(), now);
        if let Some(track) = inner.tracks.get_mut(id) {
            track.confirm(t("Bestätigt", "Confirmed"), now);
        }
        // A check that is under way still counts the old lines.
        let source = inner.sources.entry(key).or_default();
        source.run = None;
        source.due = 0;
        drop(inner);
        self.wake.notify_one();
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

    /// Asks the computer of the settings to open something.
    pub async fn open_elsewhere(&self, request: remote::Request) -> Result<(), String> {
        let (computer, code) = self.computer().await?;
        remote::ask(&computer, &code, &remote::Message::Open(request)).await?;
        Ok(())
    }

    /// The name of the computer of the settings and its code.
    pub async fn computer(&self) -> Result<(String, String), String> {
        let computer = self.config().settings.computer.trim().to_string();
        if computer.is_empty() {
            return Err(t("Kein Computer eingetragen", "No computer entered").into());
        }
        let code = self
            .secret(config::COMPUTER.into(), computer.clone())
            .await?;
        let code = code.ok_or_else(|| {
            t(
                "Der Code für den Computer fehlt in den Einstellungen",
                "The code for the computer is missing in the settings",
            )
        })?;
        Ok((computer, code))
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
                outcome.details.get(index)?.link.clone()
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

    /// The log of an entry that counts lines in Loki, and what was found there. None for any other entry.
    pub async fn live(
        &self,
        id: &str,
        zone: i32,
    ) -> Option<Result<(String, Tail, Option<Found>), String>> {
        let context = Context::new(self.config());
        let entry = context.config.entries.iter().find(|it| it.id == id)?;
        let Check::Loki(loki) = &entry.check else {
            return None;
        };
        let found = self.found(id, i64::from(loki.minutes) * 60_000);
        let parts = [&entry.group, &entry.system, &entry.name];
        let parts: Vec<_> = parts.into_iter().filter(|it| !it.is_empty()).collect();
        let title = parts.iter().map(|it| it.as_str()).collect::<Vec<_>>();
        let opened = async {
            let (instance, token) = self.grafana(&loki.instance, &context).await?;
            let tail = Tail::open(instance.clone(), token, loki.clone(), zone).await?;
            Ok((title.join(" › "), tail, found))
        };
        Some(opened.await)
    }

    fn found(&self, id: &str, length: i64) -> Option<Found> {
        let inner = self.inner.lock().unwrap();
        let track = inner.tracks.get(id)?;
        let last = track.last.as_ref()?;
        if !matches!(last.state, State::Down | State::Warning) {
            return None;
        }
        let to = last.at.or(last.read_to)?;
        Some(Found {
            from: to - length,
            to,
        })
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

    /// One outcome per entry.
    async fn ask(
        &self,
        entries: &[Entry],
        context: &Context,
        unreachable: bool,
    ) -> (Vec<Outcome>, Access) {
        let Some(first) = entries.first() else {
            return (Vec::new(), Access::Open);
        };
        let failed = |error: String| vec![Outcome::new(State::Unknown, error); entries.len()];
        if !self.programs && first.check.needs_program() {
            let text = t(
                "Auf diesem Gerät nicht möglich",
                "Not possible on this device",
            );
            return (failed(text.into()), Access::Open);
        }
        match &first.check {
            Check::Workloads {
                context: cluster,
                namespace,
                ..
            } => {
                let (kubectl, cluster, namespace) =
                    (context.kubectl.clone(), cluster.clone(), namespace.clone());
                let no_answer = || {
                    let text = t(
                        "Der Cluster ist nicht erreichbar",
                        "The cluster cannot be reached",
                    );
                    (failed(text.into()), Access::Unreachable)
                };
                if unreachable && !workloads::answers(&kubectl, &cluster).await {
                    return no_answer();
                }
                let found = {
                    let (kubectl, cluster) = (kubectl.clone(), cluster.clone());
                    blocking(move || workloads::fetch(&kubectl, &cluster, &namespace)).await
                };
                match found {
                    Ok(found) => {
                        let judge = |entry: &Entry| match &entry.check {
                            Check::Workloads { names, .. } => workloads::judge(&found, names),
                            _ => unreachable!("grouped by source"),
                        };
                        (entries.iter().map(judge).collect(), Access::Open)
                    }
                    // Such as without the VPN. That passes without the user.
                    Err(Problem::SignIn(_)) if !workloads::answers(&kubectl, &cluster).await => {
                        no_answer()
                    }
                    Err(Problem::SignIn(text)) => {
                        let hint = t(
                            "Nach der Anmeldung „Jetzt prüfen“ wählen.",
                            "Choose \"Check now\" after signing in.",
                        );
                        (failed(format!("{text} – {hint}")), Access::Blocked)
                    }
                    Err(Problem::Other(text)) => (failed(text), Access::Open),
                }
            }
            Check::Grafana { instance, .. } => {
                let (instance, token) = match self.grafana(instance, context).await {
                    Ok(found) => found,
                    Err(error) => return (failed(error), Access::Open),
                };
                let rules = match grafana::fetch(instance, token.as_deref()).await {
                    Ok(rules) => rules,
                    Err(error) => return (failed(error), Access::Open),
                };
                let judge = |entry: &Entry| match &entry.check {
                    Check::Grafana {
                        folders,
                        groups,
                        without,
                        labels,
                        firing,
                        ..
                    } => {
                        let filter = grafana::Filter {
                            folders,
                            groups,
                            without,
                            labels,
                        };
                        grafana::judge(&rules, instance, filter, *firing)
                    }
                    _ => unreachable!("grouped by source"),
                };
                (entries.iter().map(judge).collect(), Access::Open)
            }
            Check::Loki(loki) => match self.grafana(&loki.instance, context).await {
                Ok((instance, token)) => {
                    let (since, confirmed) = self.read_to(&first.id);
                    let token = token.as_deref();
                    let outcome = loki::check(loki, instance, token, since, confirmed, now()).await;
                    (vec![outcome], Access::Open)
                }
                Err(error) => (failed(error), Access::Open),
            },
            Check::Http(http) => {
                let secret = if http.auth == Auth::None {
                    Ok(None)
                } else {
                    self.secret(format!("check:{}", first.id), origin(&http.url))
                        .await
                };
                match secret {
                    Ok(secret) => (
                        vec![http::check(http, secret.as_deref()).await],
                        Access::Open,
                    ),
                    Err(error) => (failed(error), Access::Open),
                }
            }
            Check::Tcp { host, port } => (vec![tcp::check(host, *port).await], Access::Open),
            Check::Tls {
                host,
                port,
                warn_days,
            } => (
                vec![tls::check(host, *port, *warn_days).await],
                Access::Open,
            ),
            Check::Ping { host } => {
                let host = host.clone();
                (
                    vec![blocking(move || ping::check(&host)).await],
                    Access::Open,
                )
            }
        }
    }

    /// How far a log was read, and up to where the user has confirmed it.
    fn read_to(&self, id: &str) -> (Option<i64>, Option<i64>) {
        let inner = self.inner.lock().unwrap();
        let reading = inner.logs.get(id);
        (reading.map(|it| it.to), reading.and_then(|it| it.confirmed))
    }

    /// An instance with its token.
    async fn grafana<'a>(
        &self,
        id: &str,
        context: &'a Context,
    ) -> Result<(&'a Grafana, Option<String>), String> {
        let instance = context.config.instance(id).ok_or("Grafana?")?;
        let token = self
            .secret(format!("grafana:{id}"), origin(&instance.url))
            .await?;
        Ok((instance, token))
    }

    /// The system may ask the user first. The other checks must not wait for that.
    async fn secret(&self, holder: String, server: String) -> Result<Option<String>, String> {
        let secrets = self.secrets.clone();
        let found = blocking(move || secrets.get(&holder, &server)).await;
        found.map_err(|error| {
            t(
                format!("Kein Zugriff auf den Schlüsselbund: {error}"),
                format!("No access to the keychain: {error}"),
            )
        })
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

    /// Tries an entry that is not stored yet.
    pub async fn try_out(&self, entry: Entry, config: Config) -> Outcome {
        let context = Context::new(config);
        let (mut outcomes, _) = self
            .ask(std::slice::from_ref(&entry), &context, false)
            .await;
        outcomes.remove(0)
    }
}

impl Reading {
    /// What was wrong stays for `hold`, unless there is something new that is at least as bad.
    fn read(&mut self, to: i64, outcome: Outcome, now: i64, hold: i64) -> Outcome {
        self.to = to;
        let held = self
            .found
            .take()
            .filter(|(_, seen)| now.saturating_sub(*seen) < hold);
        let wrong = |state: State| matches!(state, State::Down | State::Warning);
        if wrong(outcome.state)
            && !held
                .as_ref()
                .is_some_and(|(it, _)| it.state == State::Down && outcome.state != State::Down)
        {
            let mut found = outcome.clone();
            found.at = found.at.or(Some(to));
            self.found = Some((found, now));
            return outcome;
        }
        self.found = held;
        match &self.found {
            // Whether the log can be read at all is worth knowing too.
            Some((found, _)) if outcome.state != State::Unknown => found.clone(),
            _ => outcome,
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
        Some(Line {
            connected: self.heard.is_some_and(recent),
            problem: None,
        })
    }

    fn hears_board(&self, now: i64) -> bool {
        self.board.as_ref().is_some_and(|it| it.until > now)
    }

    /// Whether NuskuBoard checks it at the moment.
    fn is_covered(&self, entry: &Entry, now: i64) -> bool {
        let able = |it: &Board| it.programs || !entry.check.needs_program();
        self.hears_board(now) && self.board.as_ref().is_some_and(able)
    }

    /// Takes over what the board knows about an entry.
    fn follow(&mut self, told: Told, now: i64) {
        let entry = self.config.entries.iter().find(|it| it.id == told.id);
        let Some(name) = entry.map(Entry::title) else {
            return;
        };
        if let Some(reading) = told.reading {
            let seen = self.confirmed.get(&told.id);
            if seen.is_some_and(|at| reading.confirmed.is_none_or(|it| it < *at)) {
                // It tells again as soon as it knows what the user has seen.
                return;
            }
            self.confirmed.remove(&told.id);
            self.logs.insert(told.id.clone(), reading);
            self.note_due.get_or_insert(now + NOTE);
        }
        if let Some(board) = &mut self.board {
            board.asked.remove(&told.id);
        }
        let last = told.track.last.as_ref();
        let message = last.map(|it| it.message.clone()).unwrap_or_default();
        let track = self.tracks.entry(told.id);
        let notice = track.or_insert_with(|| Track::new(now)).follow(told.track);
        if let Some(notice) = notice {
            self.notices.add(notice, &name, &message, now);
        }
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
            kind: match entry.check {
                Check::Http(_) => "http",
                Check::Tcp { .. } => "tcp",
                Check::Tls { .. } => "tls",
                Check::Ping { .. } => "ping",
                Check::Workloads { .. } => "workloads",
                Check::Grafana { .. } => "grafana",
                Check::Loki(_) => "loki",
            },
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
        let asked = |it: &Board| it.wanted.contains(&entry.id) || it.asked.contains(&entry.id);
        self.is_covered(entry, now()) && self.board.as_ref().is_some_and(asked)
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
            monitor.hear(same, false, vec![], now, &mut news);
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
        assert_eq!(hear(true, now).check, ["a"]);
        assert!(hear(true, now).check.is_empty());
        for at in (1000..SILENCE).step_by(10_000) {
            assert_eq!(keys(now + at), ["b"]);
        }
        let mut both = keys(now + SILENCE);
        both.sort();
        assert_eq!(both, ["a", "b"]);
        assert_ne!(hear(true, now + SILENCE).run, run);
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
            computer.hear(true, true, board.tell(), now(), &mut news);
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
        monitor.confirm_at("a", 16_500);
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
        second.confirm_at("a", 5_000_000);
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
        monitor.confirm_at("a", 2_500);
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
