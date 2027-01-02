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

//! States and how they change. Knows nothing about where a result comes from.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Ok,
    Warning,
    Down,
    /// The source could not be asked. That says nothing about the system behind it.
    Unknown,
    Paused,
}

impl State {
    fn weight(self) -> u8 {
        match self {
            Self::Paused => 0,
            Self::Ok => 1,
            Self::Unknown => 2,
            Self::Warning => 3,
            Self::Down => 4,
        }
    }

    /// `Paused` when there is nothing to look at.
    pub fn worst(states: impl IntoIterator<Item = Self>) -> Self {
        states
            .into_iter()
            .max_by_key(|state| state.weight())
            .unwrap_or(Self::Paused)
    }
}

/// One of several things behind an entry, such as a Deployment or an alert rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub name: String,
    pub state: State,
    pub message: String,
    /// Opened in the browser.
    pub link: Option<String>,
    /// In the form that `nabuedit --log` takes, such as `deployment/shop`.
    pub workload: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub state: State,
    pub message: String,
    pub latency_ms: Option<u64>,
    pub details: Vec<Detail>,
    /// Counts at once. Grafana has waited long enough before it fires.
    pub certain: bool,
    /// When it happened, if that was before the time a check usually looks at.
    pub at: Option<i64>,
    /// The page behind it, if only the check knows it.
    pub link: Option<String>,
    /// Up to when a log was read.
    pub read_to: Option<i64>,
}

const DETAILS: usize = 100;
const MESSAGE: usize = 300;
const LINK: usize = 8_000;

fn shorten(text: &mut String, length: usize) {
    if let Some((end, _)) = text.char_indices().nth(length) {
        text.truncate(end);
        text.push('…');
    }
}

impl Outcome {
    pub fn new(state: State, message: impl Into<String>) -> Self {
        Self {
            state,
            message: message.into(),
            latency_ms: None,
            details: Vec::new(),
            certain: false,
            at: None,
            link: None,
            read_to: None,
        }
    }

    /// What a server says may be endless. All of it goes to the pages and to the other device.
    pub fn limited(mut self) -> Self {
        if self.details.len() > DETAILS {
            // The worst ones stay.
            self.details
                .sort_by_key(|it| std::cmp::Reverse(it.state.weight()));
            self.details.truncate(DETAILS);
        }
        shorten(&mut self.message, MESSAGE);
        for detail in &mut self.details {
            shorten(&mut detail.name, MESSAGE);
            shorten(&mut detail.message, MESSAGE);
            detail.link.take_if(|it| it.len() > LINK);
            detail.workload.take_if(|it| it.len() > MESSAGE);
        }
        self.link.take_if(|it| it.len() > LINK);
        self
    }

    pub fn latency(mut self, latency: std::time::Duration) -> Self {
        self.latency_ms = Some(latency.as_millis() as u64);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Notice {
    Down,
    Recovered,
}

/// What is known about one entry. Times are milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub state: State,
    pub since: i64,
    pub checked: Option<i64>,
    pub last: Option<Outcome>,
    failures: u32,
    first_failure: i64,
    /// Each device tells about it by itself.
    #[serde(skip)]
    announced: bool,
}

impl Track {
    pub fn new(now: i64) -> Self {
        Self {
            state: State::Unknown,
            since: now,
            checked: None,
            last: None,
            failures: 0,
            first_failure: now,
            announced: false,
        }
    }

    /// Failures that do not count yet, so that a second look is worth it soon.
    pub fn is_unconfirmed(&self) -> bool {
        self.failures > 0 && self.state != State::Down
    }

    /// After a pause of the computer the first failures say little.
    pub fn forget_failures(&mut self) {
        if self.state != State::Down {
            self.failures = 0;
        }
    }

    /// The user has seen it. That is no recovery to tell about.
    pub fn confirm(&mut self, message: &str, now: i64) {
        self.state = State::Ok;
        self.since = now;
        self.failures = 0;
        self.announced = false;
        let link = self.last.take().and_then(|it| it.link);
        self.last = Some(Outcome {
            link,
            ..Outcome::new(State::Ok, message)
        });
    }

    /// `threshold` failures in a row make an entry `Down`. It counts as down since the first of them.
    pub fn apply(&mut self, outcome: Outcome, now: i64, threshold: u32) -> Option<Notice> {
        self.checked = Some(now);
        let mut since = now;
        let state = if outcome.state == State::Down {
            if self.failures == 0 {
                self.first_failure = now;
            }
            self.failures += 1;
            if outcome.certain || self.failures >= threshold || self.state == State::Down {
                since = self.first_failure;
                State::Down
            } else {
                self.state
            }
        } else {
            self.failures = 0;
            outcome.state
        };
        if state != self.state {
            self.state = state;
            self.since = since;
        }
        self.last = Some(outcome);
        self.notice()
    }

    /// The clocks of two devices differ.
    pub fn shift(&mut self, by: i64) {
        let last = self.last.as_mut();
        let (at, read_to) = last.map_or((None, None), |it| (it.at.as_mut(), it.read_to.as_mut()));
        let times = [
            Some(&mut self.since),
            Some(&mut self.first_failure),
            self.checked.as_mut(),
            at,
            read_to,
        ];
        for time in times.into_iter().flatten() {
            *time += by;
        }
    }

    /// The user knows about it, from wherever. Then there is nothing to tell about its end.
    pub fn settle(&mut self) {
        self.announced = false;
    }

    /// Another device has looked.
    pub fn follow(&mut self, other: Self) -> Option<Notice> {
        let announced = self.announced;
        *self = Self { announced, ..other };
        self.notice()
    }

    fn notice(&mut self) -> Option<Notice> {
        match self.state {
            State::Down if !self.announced => {
                self.announced = true;
                Some(Notice::Down)
            }
            State::Ok | State::Warning if self.announced => {
                self.announced = false;
                Some(Notice::Recovered)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endless_answer_is_cut_and_the_worst_stays() {
        let detail = |state, length: usize| Detail {
            name: "ü".repeat(length),
            state,
            message: String::new(),
            link: Some("x".repeat(length)),
            workload: None,
        };
        let mut outcome = Outcome::new(State::Down, "x".repeat(1_000));
        outcome.details = vec![detail(State::Ok, 1); 200];
        outcome.details.push(detail(State::Down, 10_000));
        let outcome = outcome.limited();
        assert_eq!(outcome.message.chars().count(), MESSAGE + 1);
        assert_eq!(outcome.details.len(), DETAILS);
        let first = &outcome.details[0];
        assert_eq!((first.state, &first.link), (State::Down, &None));
        assert_eq!(first.name.chars().count(), MESSAGE + 1);
    }

    #[test]
    fn what_another_device_saw_is_announced_once() {
        let (mut own, mut other) = (Track::new(0), Track::new(0));
        apply(&mut other, State::Down, 1);
        assert_eq!(own.follow(other.clone()), None);
        apply(&mut other, State::Down, 2);
        assert_eq!(own.follow(other.clone()), Some(Notice::Down));
        assert_eq!(own.follow(other.clone()), None);
        apply(&mut other, State::Ok, 3);
        assert_eq!(own.follow(other), Some(Notice::Recovered));
    }

    fn apply(track: &mut Track, state: State, now: i64) -> Option<Notice> {
        track.apply(Outcome::new(state, ""), now, 2)
    }

    #[test]
    fn is_down_only_after_failures_in_a_row_and_since_the_first() {
        let mut track = Track::new(0);
        assert_eq!(apply(&mut track, State::Ok, 1), None);
        assert_eq!(apply(&mut track, State::Down, 2), None);
        assert!(track.is_unconfirmed() && track.state == State::Ok);
        assert_eq!(apply(&mut track, State::Ok, 3), None);
        assert_eq!(apply(&mut track, State::Down, 4), None);
        assert_eq!(apply(&mut track, State::Down, 5), Some(Notice::Down));
        assert_eq!((track.state, track.since), (State::Down, 4));
        assert_eq!(apply(&mut track, State::Down, 6), None);
        assert_eq!(apply(&mut track, State::Ok, 7), Some(Notice::Recovered));
        assert_eq!((track.state, track.since), (State::Ok, 7));
    }

    #[test]
    fn a_lost_source_is_neither_a_failure_nor_a_recovery() {
        let mut track = Track::new(0);
        apply(&mut track, State::Down, 1);
        assert_eq!(apply(&mut track, State::Down, 2), Some(Notice::Down));
        assert_eq!(apply(&mut track, State::Unknown, 3), None);
        assert_eq!(track.state, State::Unknown);
        apply(&mut track, State::Down, 4);
        assert_eq!(apply(&mut track, State::Down, 5), None);
        assert_eq!(
            apply(&mut track, State::Warning, 6),
            Some(Notice::Recovered)
        );
    }

    #[test]
    fn a_certain_failure_counts_at_once() {
        let mut outcome = Outcome::new(State::Down, "");
        outcome.certain = true;
        assert_eq!(Track::new(0).apply(outcome, 1, 3), Some(Notice::Down));
    }

    #[test]
    fn the_worst_state_wins() {
        use State::*;
        assert_eq!(State::worst([Ok, Unknown, Warning, Paused]), Warning);
        assert_eq!(State::worst([Ok, Unknown]), Unknown);
        assert_eq!(State::worst([Ok, Down, Warning]), Down);
        assert_eq!(State::worst([]), Paused);
    }
}
