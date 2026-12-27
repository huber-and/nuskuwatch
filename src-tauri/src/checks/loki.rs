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

//! Counts log lines in Loki, through Grafana. So the token of Grafana is enough, and the lines stay where they are.

use std::time::Instant;

use reqwest::Url;
use serde::Deserialize;
use serde_json::{json, Value};

use super::grafana::get;
use crate::config::{Grafana, Loki};
use crate::lang::t;
use crate::monitor::now;
use crate::state::{Detail, Outcome, State};

/// How many of the lines are shown.
const SHOWN: usize = 3;
const MAX_LINE: usize = 200;

#[derive(Debug, Deserialize)]
struct Source {
    uid: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

pub async fn check(loki: &Loki, instance: &Grafana, token: Option<&str>) -> Outcome {
    match count_and_judge(loki, instance, token).await {
        Ok(outcome) => outcome,
        Err(error) => Outcome::new(State::Unknown, error),
    }
}

async fn count_and_judge(
    loki: &Loki,
    instance: &Grafana,
    token: Option<&str>,
) -> Result<Outcome, String> {
    let list = get(instance, token, "/api/datasources", &[]).await?;
    let source = choose(&list, &loki.source)?;
    let api = format!("/api/datasources/proxy/uid/{}/loki/api/v1", source.uid);
    let minutes = loki.minutes;

    let started = Instant::now();
    // On a line of its own, in case the query ends with a comment.
    let query = format!("sum(count_over_time({}\n[{minutes}m]))", loki.query.trim());
    let path = format!("{api}/query");
    let answer = get(instance, token, &path, &[("query", &query)]).await?;
    let count = count_in(&answer)?;
    let latency = started.elapsed();

    let state = match count {
        _ if loki.down > 0 && count >= loki.down => State::Down,
        _ if loki.warning > 0 && count >= loki.warning => State::Warning,
        _ => State::Ok,
    };
    let message = t(
        format!("{count} Zeilen in {minutes} min"),
        format!("{count} lines in {minutes} min"),
    );
    let mut outcome = Outcome::new(state, message).latency(latency);
    // The threshold is the user's own. A second look would find the same lines.
    outcome.certain = true;
    if state != State::Ok {
        let start = (now() - i64::from(minutes) * 60_000) * 1_000_000;
        let params = [
            ("query", loki.query.trim()),
            ("start", &start.to_string()),
            ("limit", &SHOWN.to_string()),
            ("direction", "backward"),
        ];
        let path = format!("{api}/query_range");
        // The count stands, even if the lines cannot be had.
        let lines = get(instance, token, &path, &params).await;
        let link = explore(instance, &source.uid, loki);
        outcome.details = lines
            .map(|answer| lines_in(&answer, state, link.as_deref()))
            .unwrap_or_default();
    }
    Ok(outcome)
}

/// By name or uid. Without either, the only one there is.
fn choose(list: &[u8], wanted: &str) -> Result<Source, String> {
    let sources: Vec<Source> = serde_json::from_slice(list).map_err(|_| nonsense())?;
    let wanted = wanted.trim();
    let mut found: Vec<Source> = sources
        .into_iter()
        .filter(|it| it.kind == "loki")
        .filter(|it| wanted.is_empty() || it.name == wanted || it.uid == wanted)
        // It becomes part of a path.
        .filter(|it| {
            let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
            !it.uid.is_empty() && it.uid.chars().all(plain)
        })
        .collect();
    match found.len() {
        0 => Err(t(
            "Grafana zeigt dem Token keine passende Loki-Datenquelle",
            "Grafana shows the token no matching Loki data source",
        )
        .into()),
        1 => Ok(found.remove(0)),
        _ => {
            let names: Vec<_> = found.iter().map(|it| it.name.as_str()).collect();
            let names = names.join(", ");
            Err(t(
                format!("Mehrere Loki-Datenquellen, bitte eine angeben: {names}"),
                format!("Several Loki data sources, please name one: {names}"),
            ))
        }
    }
}

fn nonsense() -> String {
    t(
        "Loki hat unverständlich geantwortet",
        "Loki gave an answer that makes no sense",
    )
    .into()
}

/// Loki leaves the result empty when no line matches.
fn count_in(answer: &[u8]) -> Result<u64, String> {
    let answer: Value = serde_json::from_slice(answer).map_err(|_| nonsense())?;
    let result = answer["data"]["result"].as_array().ok_or_else(nonsense)?;
    let Some(first) = result.first() else {
        return Ok(0);
    };
    let count = first["value"][1].as_str().and_then(|it| it.parse().ok());
    count.map(|it: f64| it as u64).ok_or_else(nonsense)
}

/// The newest first. The streams come one after another, so the time decides.
fn lines_in(answer: &[u8], state: State, link: Option<&str>) -> Vec<Detail> {
    let answer: Value = serde_json::from_slice(answer).unwrap_or_default();
    let mut lines = Vec::new();
    for stream in answer["data"]["result"].as_array().into_iter().flatten() {
        let labels = &stream["stream"];
        let name = ["app", "service_name", "container", "pod", "job"]
            .iter()
            .find_map(|label| labels[*label].as_str())
            .unwrap_or("Loki");
        for value in stream["values"].as_array().into_iter().flatten() {
            let time: u64 = value[0]
                .as_str()
                .and_then(|it| it.parse().ok())
                .unwrap_or(0);
            let line = value[1].as_str().unwrap_or_default().trim();
            lines.push((time, name, line));
        }
    }
    lines.sort_by_key(|(time, ..)| std::cmp::Reverse(*time));
    let detail = |(_, name, line): (u64, &str, &str)| Detail {
        name: name.into(),
        state,
        message: line.chars().take(MAX_LINE).collect(),
        link: link.map(Into::into),
        workload: None,
    };
    lines.into_iter().take(SHOWN).map(detail).collect()
}

/// The page of Grafana that shows the lines.
fn explore(instance: &Grafana, uid: &str, loki: &Loki) -> Option<String> {
    let source = json!({ "type": "loki", "uid": uid });
    let panes = json!({ "nusku": {
        "datasource": uid,
        "queries": [{ "refId": "A", "expr": loki.query.trim(), "datasource": source }],
        "range": { "from": format!("now-{}m", loki.minutes.max(60)), "to": "now" },
    }});
    let page = format!("{}/explore", instance.url.trim_end_matches('/'));
    let params = [("schemaVersion", "1"), ("panes", &panes.to_string())];
    Url::parse_with_params(&page, params).ok().map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::http::tests::serve;

    const SOURCES: &str = r#"[{"uid":"m","name":"Mimir","type":"prometheus"},{"uid":"l-1","name":"Loki","type":"loki"}]"#;
    const COUNT: &str =
        r#"{"data":{"resultType":"vector","result":[{"metric":{},"value":[1.5,"12"]}]}}"#;
    const LINES: &str = r#"{"data":{"resultType":"streams","result":[
      {"stream":{"app":"shop"},"values":[["100","old"],["300","  newest "]]},
      {"stream":{"x":"y"},"values":[["200","middle"],["50","oldest"]]}]}}"#;

    fn loki(warning: u64, down: u64) -> Loki {
        Loki {
            instance: "g".into(),
            source: String::new(),
            query: r#"{app="shop"} |= "ERROR""#.into(),
            minutes: 5,
            warning,
            down,
        }
    }

    fn instance(url: &str) -> Grafana {
        Grafana {
            id: "g".into(),
            name: "g".into(),
            url: url.into(),
        }
    }

    #[tokio::test]
    async fn counts_and_shows_the_newest_lines() {
        let answers = [SOURCES, COUNT, LINES].map(|body| ("200 OK", body.into()));
        let (url, requests) = serve(answers.into());
        let outcome = check(&loki(1, 100), &instance(&url), Some("abc")).await;
        assert_eq!(outcome.state, State::Warning);
        assert_eq!(outcome.message, "12 lines in 5 min");
        let shown: Vec<_> = outcome
            .details
            .iter()
            .map(|it| it.message.as_str())
            .collect();
        assert_eq!(shown, ["newest", "middle", "old"]);
        assert_eq!(outcome.details[0].name, "shop");
        let link = outcome.details[0].link.as_deref().unwrap();
        assert!(
            link.contains("/explore?schemaVersion=1&panes=%7B"),
            "{link}"
        );
        assert!(requests.recv().unwrap().contains("Bearer abc"));
        let query = requests.recv().unwrap();
        assert!(query.starts_with(
            "GET /api/datasources/proxy/uid/l-1/loki/api/v1/query?query=sum%28count_over_time%28"
        ));
        let range = requests.recv().unwrap();
        assert!(range.contains("/query_range?") && range.contains("limit=3"));
    }

    #[tokio::test]
    async fn thresholds_decide_and_zero_turns_them_off() {
        for (warning, down, state) in [
            (13, 0, State::Ok),
            (0, 12, State::Down),
            (12, 13, State::Warning),
        ] {
            let answers = [SOURCES, COUNT, LINES].map(|body| ("200 OK", body.into()));
            let (url, _requests) = serve(answers.into());
            let outcome = check(&loki(warning, down), &instance(&url), Some("a")).await;
            assert_eq!(outcome.state, state);
        }
        let empty = br#"{"data":{"result":[]}}"#;
        assert_eq!(count_in(empty), Ok(0));
        assert!(count_in(b"<html>").is_err());
    }

    #[tokio::test]
    async fn a_refusal_is_unknown_and_says_why() {
        let (url, _requests) = serve(vec![
            ("200 OK", SOURCES.into()),
            ("400 X", "parse error at line 1\nmore".into()),
        ]);
        let outcome = check(&loki(1, 0), &instance(&url), Some("a")).await;
        assert_eq!(outcome.state, State::Unknown);
        assert!(outcome.message.contains("parse error at line 1"));
    }

    #[test]
    fn finds_the_data_source() {
        let two = r#"[{"uid":"a","name":"A","type":"loki"},{"uid":"b","name":"B","type":"loki"}]"#;
        assert_eq!(choose(SOURCES.as_bytes(), "").unwrap().uid, "l-1");
        assert_eq!(choose(two.as_bytes(), "B").unwrap().uid, "b");
        assert_eq!(choose(two.as_bytes(), "a").unwrap().uid, "a");
        assert!(choose(two.as_bytes(), "").unwrap_err().contains("A, B"));
        assert!(choose(SOURCES.as_bytes(), "Mimir").is_err());
        let path = r#"[{"uid":"../x","name":"A","type":"loki"}]"#;
        assert!(choose(path.as_bytes(), "").is_err());
    }
}
