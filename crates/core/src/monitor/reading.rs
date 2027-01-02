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

//! How far the logs were read, what was found there, and the file that remembers it for the next start.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::ask::Context;
use super::{blocking, now, Monitor};
use crate::config::{self, Check};
use crate::live::{Found, Tail};
use crate::log;
use crate::state::{Outcome, State};

/// How far the log of an entry was read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub(super) to: i64,
    /// The last thing that was wrong, and when it was seen. The log moves on, but somebody should look at it.
    pub(super) found: Option<(Outcome, i64)>,
    /// The user has seen everything up to here.
    pub(super) confirmed: Option<i64>,
}

/// What is written down about a log. Its lines stay where they are.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Note {
    to: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    confirmed: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    found: Option<Finding>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Finding {
    state: State,
    message: String,
    at: Option<i64>,
    link: Option<String>,
}

impl Reading {
    /// The clocks of two devices differ.
    pub fn shift(&mut self, by: i64) {
        self.to += by;
        if let Some((found, seen)) = &mut self.found {
            *seen += by;
            for time in [&mut found.at, &mut found.read_to].into_iter().flatten() {
                *time += by;
            }
        }
        if let Some(confirmed) = &mut self.confirmed {
            *confirmed += by;
        }
    }

    /// What was wrong stays for `hold`, unless there is something new that is at least as bad.
    pub(super) fn read(&mut self, to: i64, outcome: Outcome, now: i64, hold: i64) -> Outcome {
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

impl Monitor {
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
        {
            let mut inner = self.inner.lock().unwrap();
            inner.logs = readings.collect();
            // The board may not have heard of it before the computer was turned off.
            let confirmed = inner.logs.iter();
            inner.confirmed = confirmed
                .filter_map(|(id, it)| Some((id.clone(), it.confirmed?)))
                .collect();
        }
        Self {
            notes: Some(path),
            ..self
        }
    }

    /// What has to be written down now, if anything.
    pub(super) fn notes_at(&self, now: i64) -> Option<HashMap<String, Note>> {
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

    pub(super) async fn write_notes(&self, now: i64) {
        let (Some(path), Some(notes)) = (self.notes.clone(), self.notes_at(now)) else {
            return;
        };
        if let Err(error) = blocking(move || config::write(&path, &notes)).await {
            log::note(&error);
        }
    }

    /// How far a log was read, and up to where the user has confirmed it.
    pub(super) fn read_to(&self, id: &str) -> (Option<i64>, Option<i64>) {
        let inner = self.inner.lock().unwrap();
        let reading = inner.logs.get(id);
        (reading.map(|it| it.to), reading.and_then(|it| it.confirmed))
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

    pub(super) fn found(&self, id: &str, length: i64) -> Option<Found> {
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
}
