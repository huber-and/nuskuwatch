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

//! Reads the state of alert rules. The thresholds stay in Grafana.

use std::collections::BTreeMap;
use std::time::Duration;

use reqwest::Url;
use serde::Deserialize;

use super::http::{client, reason};
use crate::config::{Firing, Grafana};
use crate::lang::t;
use crate::state::{Detail, Outcome, State};

/// Much more than hundreds of rules or the lines of a log. Otherwise it could fill the memory.
const MAX_ANSWER: usize = 16 * 1024 * 1024;

/// Grafana puts the answer together from all rules, which takes longer than a health page.
const TIMEOUT: Duration = Duration::from_secs(20);

/// Only what is needed, and nothing of it is required: the endpoint is not part of the documented API.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Answer {
    data: Data,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Data {
    groups: Vec<Group>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Group {
    name: String,
    /// The title of the folder.
    file: String,
    rules: Vec<RawRule>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RawRule {
    uid: String,
    name: String,
    state: String,
    health: String,
    last_error: String,
    labels: Option<BTreeMap<String, String>>,
    is_paused: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    folder: String,
    group: String,
    uid: String,
    name: String,
    state: String,
    health: String,
    error: String,
    labels: BTreeMap<String, String>,
}

pub async fn fetch(instance: &Grafana, token: Option<&str>) -> Result<Vec<Rule>, String> {
    let path = "/api/prometheus/grafana/api/v1/rules";
    rules_in(&get(instance, token, path, &[]).await?)
}

/// Asks Grafana, or a data source behind it.
pub async fn get(
    instance: &Grafana,
    token: Option<&str>,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Vec<u8>, String> {
    let token = token.ok_or_else(|| t("Das Token fehlt", "The token is missing"))?;
    let address = format!("{}{path}", instance.url.trim_end_matches('/'));
    let mut url = Url::parse(&address).map_err(|error| error.to_string())?;
    if !params.is_empty() {
        url.query_pairs_mut().extend_pairs(params);
    }
    // A redirect would lead to the page for signing in.
    let response = client(false, TIMEOUT)?.get(url).bearer_auth(token).send();
    let mut response = response.await.map_err(|error| reason(&error))?;
    let status = response.status().as_u16();
    let refused = match status {
        300..=399 | 401 => t(
            "Grafana nimmt das Token nicht an",
            "Grafana does not accept the token",
        ),
        403 => t(
            "Das Token darf das in Grafana nicht lesen",
            "The token may not read this in Grafana",
        ),
        _ => "",
    };
    if !refused.is_empty() {
        return Err(refused.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| reason(&error))? {
        if body.len() + chunk.len() > MAX_ANSWER {
            return Err(t(
                "Die Antwort von Grafana ist zu groß",
                "The answer of Grafana is too large",
            )
            .into());
        }
        body.extend_from_slice(&chunk);
    }
    match status {
        200 => Ok(body),
        // Such as a mistake in the query.
        400 => {
            let text = String::from_utf8_lossy(&body);
            let line: String = text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect();
            Err(format!("Grafana: HTTP 400 {line}").trim().into())
        }
        _ => Err(format!("Grafana: HTTP {status}")),
    }
}

fn rules_in(body: &[u8]) -> Result<Vec<Rule>, String> {
    let answer: Answer = serde_json::from_slice(body).map_err(|_| {
        t(
            "Grafana hat unverständlich geantwortet",
            "Grafana gave an answer that makes no sense",
        )
    })?;
    let mut rules = Vec::new();
    for group in answer.data.groups {
        // Recording rules have no state.
        for rule in group.rules.into_iter().filter(|it| !it.state.is_empty()) {
            if rule.is_paused {
                continue;
            }
            rules.push(Rule {
                folder: group.file.clone(),
                group: group.name.clone(),
                uid: rule.uid,
                name: rule.name,
                state: rule.state.to_lowercase(),
                health: rule.health.to_lowercase(),
                error: rule.last_error,
                labels: rule.labels.unwrap_or_default(),
            });
        }
    }
    Ok(rules)
}

/// Which rules an entry is about. What is empty does not matter.
#[derive(Clone, Copy, Debug)]
pub struct Filter<'a> {
    pub folders: &'a [String],
    pub groups: &'a [String],
    /// Groups that are left out.
    pub without: &'a [String],
    pub labels: &'a BTreeMap<String, String>,
}

impl Filter<'_> {
    fn wants(&self, rule: &Rule) -> bool {
        (self.folders.is_empty() || self.folders.contains(&rule.folder))
            && (self.groups.is_empty() || self.groups.contains(&rule.group))
            && !self.without.contains(&rule.group)
            && self
                .labels
                .iter()
                .all(|(key, value)| rule.labels.get(key) == Some(value))
    }
}

/// The rules an entry asks for. Only those that need attention become details.
pub fn judge(rules: &[Rule], instance: &Grafana, filter: Filter, firing: Firing) -> Outcome {
    let wanted: Vec<&Rule> = rules.iter().filter(|rule| filter.wants(rule)).collect();
    if wanted.is_empty() {
        return Outcome::new(
            State::Unknown,
            t("Keine passende Alarmregel", "No matching alert rule"),
        );
    }
    let details: Vec<Detail> = wanted
        .iter()
        .filter_map(|rule| {
            let (state, message) = rule.judge(firing)?;
            Some(Detail {
                name: rule.name.clone(),
                state,
                message,
                link: rule.link(instance),
                workload: None,
            })
        })
        .collect();
    let message = match details.as_slice() {
        [] => t(
            format!("{} Regeln ruhig", wanted.len()),
            format!("{} rules quiet", wanted.len()),
        ),
        [only] => format!("{}: {}", only.name, only.message),
        several => t(
            format!("{} von {} Regeln auffällig", several.len(), wanted.len()),
            format!("{} of {} rules need attention", several.len(), wanted.len()),
        ),
    };
    let state = State::worst(details.iter().map(|it| it.state).chain([State::Ok]));
    let mut outcome = Outcome::new(state, message);
    outcome.details = details;
    outcome.certain = true;
    outcome
}

impl Rule {
    /// Nothing for a rule that is quiet.
    fn judge(&self, firing: Firing) -> Option<(State, String)> {
        let trouble = self.trouble();
        // First, because one server can be on fire while another one of the same rule gives no data.
        if self.state == "firing" {
            let text = t("Alarm ausgelöst", "Firing").to_string();
            let text = trouble.map_or(text.clone(), |it| format!("{text} · {it}"));
            return Some((self.severity(firing), text));
        }
        if let Some(trouble) = trouble {
            return Some((State::Unknown, trouble));
        }
        let pending = self.state == "pending";
        pending.then(|| (State::Warning, t("Alarm steht an", "Pending").into()))
    }

    fn severity(&self, firing: Firing) -> State {
        match firing {
            Firing::Down => State::Down,
            Firing::Warning => State::Warning,
            Firing::Severity => {
                let severity = self.labels.get("severity").map(|it| it.to_lowercase());
                match severity.as_deref() {
                    Some("warning" | "warn" | "info" | "low" | "minor") => State::Warning,
                    _ => State::Down,
                }
            }
        }
    }

    /// Why Grafana could not evaluate the rule, or not for everything.
    fn trouble(&self) -> Option<String> {
        match self.health.as_str() {
            "error" | "err" => {
                let error = self.error.lines().next().unwrap_or_default();
                let error: String = error.chars().take(120).collect();
                let text = t("Auswertung fehlgeschlagen", "Evaluation failed");
                let separator = if error.is_empty() { "" } else { ": " };
                Some(format!("{text}{separator}{error}"))
            }
            "nodata" => Some(t("Keine Daten", "No data").into()),
            _ => None,
        }
    }

    fn link(&self, instance: &Grafana) -> Option<String> {
        let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
        (!self.uid.is_empty() && self.uid.chars().all(plain)).then(|| {
            let url = instance.url.trim_end_matches('/');
            format!("{url}/alerting/grafana/{}/view", self.uid)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::http::tests::serve;

    const ANSWER: &str = r#"{"status":"success","data":{"groups":[
      {"name":"g","file":"Prod","folderUid":"p","rules":[
        {"uid":"r1","name":"Latency","state":"firing","health":"ok","type":"alerting","labels":{"severity":"warning","team":"a"}},
        {"uid":"r2","name":"Errors","state":"inactive","health":"ok","type":"alerting","labels":{"team":"a"}},
        {"uid":"r3","name":"Disk","state":"pending","health":"ok","type":"alerting","labels":{"team":"b"}},
        {"uid":"r4","name":"Off","state":"firing","health":"ok","isPaused":true},
        {"name":"record","health":"ok","type":"recording"}]},
      {"name":"h","file":"Test","rules":[
        {"uid":"r5","name":"Query","state":"inactive","health":"error","lastError":"bad gateway\nmore"},
        {"uid":"r6","name":"Gone","state":"inactive","health":"nodata","labels":null}]},
      {"name":"i","file":"Mixed","rules":[
        {"uid":"r7","name":"Servers","state":"firing","health":"nodata"}]}]}}"#;

    fn instance(url: &str) -> Grafana {
        Grafana {
            id: "g".into(),
            name: "g".into(),
            url: url.into(),
        }
    }

    fn judged(folders: &[&str], labels: &[(&str, &str)], firing: Firing) -> Outcome {
        let folders: Vec<_> = folders.iter().map(ToString::to_string).collect();
        let labels = labels.iter().map(|(k, v)| ((*k).into(), (*v).into()));
        let rules = rules_in(ANSWER.as_bytes()).unwrap();
        judge(
            &rules,
            &instance("https://g/sub/"),
            Filter {
                folders: &folders,
                groups: &[],
                without: &[],
                labels: &labels.collect(),
            },
            firing,
        )
    }

    #[test]
    fn filters_and_judges_rules() {
        let prod = judged(&["Prod"], &[], Firing::Down);
        assert_eq!((prod.state, prod.details.len()), (State::Down, 2));
        assert_eq!(prod.message, "2 of 3 rules need attention");
        assert_eq!(
            prod.details[0].link.as_deref(),
            Some("https://g/sub/alerting/grafana/r1/view")
        );
        let by_severity = judged(&["Prod"], &[("team", "a")], Firing::Severity);
        assert_eq!(by_severity.state, State::Warning);
        assert_eq!(by_severity.message, "Latency: Firing");
        assert_eq!(judged(&["No"], &[], Firing::Down).state, State::Unknown);
        let test = judged(&["Test"], &[], Firing::Down);
        assert_eq!(test.state, State::Unknown);
        assert_eq!(test.details[0].message, "Evaluation failed: bad gateway");
        let mixed = judged(&["Mixed"], &[], Firing::Down);
        assert_eq!(mixed.state, State::Down);
        assert_eq!(mixed.details[0].message, "Firing · No data");
    }

    #[test]
    fn a_group_goes_to_one_entry_and_not_to_the_other() {
        let rules = rules_in(ANSWER.as_bytes()).unwrap();
        let names = |groups: &[String], without: &[String]| -> Vec<String> {
            let filter = Filter {
                folders: &[],
                groups,
                without,
                labels: &BTreeMap::new(),
            };
            let wanted = rules.iter().filter(|rule| filter.wants(rule));
            wanted.map(|rule| rule.name.clone()).collect()
        };
        let g = ["g".to_string()];
        assert_eq!(names(&g, &[]), ["Latency", "Errors", "Disk"]);
        assert_eq!(names(&[], &g), ["Query", "Gone", "Servers"]);
        assert_eq!(names(&[], &[]).len(), 6);
    }

    #[test]
    fn stays_calm_about_unknown_answers() {
        assert_eq!(rules_in(b"{}").unwrap(), []);
        assert!(rules_in(b"<html>").is_err());
    }

    #[tokio::test]
    async fn an_endless_answer_is_refused() {
        let (url, _requests) = serve(vec![("200 OK", "x".repeat(MAX_ANSWER + 1))]);
        let answer = get(&instance(&url), Some("a"), "/", &[]).await;
        assert!(answer.unwrap_err().contains("too large"));
    }

    #[tokio::test]
    async fn sends_the_token_and_explains_a_refusal() {
        let (url, requests) = serve(vec![
            ("200 OK", ANSWER.into()),
            ("302 X\r\nLocation: /login", String::new()),
            ("403 X", String::new()),
        ]);
        let instance = instance(&format!("{url}/"));
        assert_eq!(fetch(&instance, Some("abc")).await.unwrap().len(), 6);
        let request = requests.recv().unwrap();
        assert!(request.starts_with("GET /api/prometheus/grafana/api/v1/rules "));
        assert!(request.contains("Bearer abc"));
        assert!(fetch(&instance, Some("abc"))
            .await
            .unwrap_err()
            .contains("accept"));
        assert!(fetch(&instance, Some("abc"))
            .await
            .unwrap_err()
            .contains("may not"));
        assert!(fetch(&instance, None).await.is_err());
    }
}
