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
use crate::state::{Detail, Outcome, State};

/// How many of the lines are shown.
const SHOWN: usize = 3;
const MAX_LINE: usize = 200;
/// A check comes a little late without having missed anything.
const LATE: i64 = 60_000;
/// The names Grafana gives the time and the line in its table.
const TIME: &str = "Time";
const LINE: &str = "Line";
/// The line, where Grafana 13 lists the columns.
const BODY: &str = "___LOG_LINE_BODY___";
/// What happened before is often the reason.
const BEFORE: i64 = 55 * 60_000;
/// How far to look back after a long sleep.
const DAY: i64 = 24 * 60 * 60_000;
/// How many lines Grafana fetches for the link. With stack traces, its usual 1000 take longer than it waits.
const LINKED: usize = 100;

#[derive(Debug, Deserialize)]
pub struct Source {
    pub uid: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

/// `since` is the end of the time that was looked at before. What came after it is made up for.
/// Lines up to `confirmed` do not count any more.
pub async fn check(
    loki: &Loki,
    instance: &Grafana,
    token: Option<&str>,
    since: Option<i64>,
    confirmed: Option<i64>,
    now: i64,
) -> Outcome {
    match count_and_judge(loki, instance, token, since, confirmed, now).await {
        Ok(outcome) => outcome,
        Err(error) => Outcome::new(State::Unknown, error),
    }
}

async fn count_and_judge(
    loki: &Loki,
    instance: &Grafana,
    token: Option<&str>,
    since: Option<i64>,
    confirmed: Option<i64>,
    now: i64,
) -> Result<Outcome, String> {
    let list = get(instance, token, "/api/datasources", &[]).await?;
    let source = choose(&list, &loki.source)?;
    let api = format!("/api/datasources/proxy/uid/{}/loki/api/v1", source.uid);
    let minutes = loki.minutes;

    let started = Instant::now();
    let usual = i64::from(minutes) * 60_000;
    let gap = since.map_or(usual, |since| (now - since).clamp(usual, DAY));
    let gap = confirmed.map_or(gap, |confirmed| gap.min((now - confirmed).max(1_000)));
    let counting = |length: i64| {
        // On a line of its own, in case the query ends with a comment.
        let query = loki.query.trim();
        format!("sum(count_over_time({query}\n[{}s]))", length / 1000)
    };
    let (count, end, length) = if gap <= usual + LATE {
        let params = [("query", counting(gap)), ("time", nanoseconds(now))];
        let answer = ask(instance, token, &format!("{api}/query"), &params).await?;
        (count_in(&answer)?, now, gap)
    } else {
        // Piece by piece, so that the limits keep their meaning. The worst piece counts.
        let pieces = gap / usual;
        let begin = now - pieces * usual;
        let params = [
            ("query", counting(usual)),
            ("start", nanoseconds(now - (pieces - 1) * usual)),
            ("end", nanoseconds(now)),
            ("step", format!("{}s", usual / 1000)),
        ];
        let answer = ask(instance, token, &format!("{api}/query_range"), &params).await?;
        let (count, end) = peak_in(&answer)?.unwrap_or((0, now));
        let found = (count, end.min(now), usual);
        // What is left at the beginning is shorter. Anything before it was read or confirmed.
        let rest = gap % usual;
        let before = if rest < 1_000 {
            0
        } else {
            let params = [("query", counting(rest)), ("time", nanoseconds(begin))];
            count_in(&ask(instance, token, &format!("{api}/query"), &params).await?)?
        };
        if before > found.0 {
            (before, begin, rest)
        } else {
            found
        }
    };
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
    outcome.read_to = Some(now);
    // Lines that came later must not push out what was found.
    let until = (state != State::Ok).then_some(end);
    outcome.link = explore(instance, &source.uid, loki, end - length, until);
    if state != State::Ok {
        outcome.at = (end < now).then_some(end);
        let params = |query: &str| {
            [
                ("query", query.into()),
                ("start", nanoseconds(end - length)),
                ("end", nanoseconds(end)),
                ("limit", SHOWN.to_string()),
                ("direction", "backward".into()),
            ]
        };
        let path = format!("{api}/query_range");
        let mut lines = ask(instance, token, &path, &params(&formatted(loki))).await;
        if lines.is_err() && !loki.format.trim().is_empty() {
            // Better as they are than none.
            lines = ask(instance, token, &path, &params(loki.query.trim())).await;
        }
        // The count stands, even if the lines cannot be had.
        outcome.details = lines
            .map(|answer| lines_in(&answer, state, outcome.link.as_deref()))
            .unwrap_or_default();
    }
    Ok(outcome)
}

pub fn nanoseconds(time: i64) -> String {
    (time * 1_000_000).to_string()
}

pub async fn ask(
    instance: &Grafana,
    token: Option<&str>,
    path: &str,
    params: &[(&str, String)],
) -> Result<Vec<u8>, String> {
    let params: Vec<_> = params
        .iter()
        .map(|(name, it)| (*name, it.as_str()))
        .collect();
    get(instance, token, path, &params).await
}

/// By name or uid. Without either, the only one there is.
pub fn choose(list: &[u8], wanted: &str) -> Result<Source, String> {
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

pub fn nonsense() -> String {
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
    number(&first["value"][1]).ok_or_else(nonsense)
}

fn number(value: &Value) -> Option<u64> {
    let number: f64 = value.as_str()?.parse().ok()?;
    Some(number as u64)
}

/// The highest count and when its piece of time ended. The latest one of several.
fn peak_in(answer: &[u8]) -> Result<Option<(u64, i64)>, String> {
    let answer: Value = serde_json::from_slice(answer).map_err(|_| nonsense())?;
    let result = answer["data"]["result"].as_array().ok_or_else(nonsense)?;
    let points = result.iter().filter_map(|it| it["values"].as_array());
    let points = points.flatten().map(|point| {
        let end = (point[0].as_f64()? * 1000.0) as i64;
        Some((number(&point[1])?, end))
    });
    let points: Option<Vec<_>> = points.collect();
    Ok(points.ok_or_else(nonsense)?.into_iter().max())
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
            // A format can put a stack trace below.
            let line = value[1].as_str().unwrap_or_default().trim();
            let line = line.lines().next().unwrap_or_default();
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

/// The query with what makes its lines easy to read.
fn formatted(loki: &Loki) -> String {
    // On a line of its own, in case the query ends with a comment.
    let query = format!("{}\n{}", loki.query.trim(), loki.format.trim());
    query.trim().into()
}

/// The page of Grafana that shows the lines.
fn explore(
    instance: &Grafana,
    uid: &str,
    loki: &Loki,
    start: i64,
    until: Option<i64>,
) -> Option<String> {
    let source = json!({ "type": "loki", "uid": uid });
    let mut pane = json!({
        "datasource": uid,
        "queries": [{ "refId": "A", "expr": formatted(loki), "datasource": source, "maxLines": LINKED }],
        // A fixed start: what was found may be looked at much later.
        "range": { "from": (start - BEFORE).to_string(), "to": until.map_or("now".into(), |it| it.to_string()) },
    });
    if !loki.fields.is_empty() {
        // Grafana shows nothing but the columns named here, so the time and the line are among them.
        let with = |line| {
            let fields = loki.fields.iter().map(String::as_str);
            let columns: Vec<_> = [TIME].into_iter().chain(fields).chain([line]).collect();
            columns
        };
        // Older versions read `columns`, newer ones `displayedFields`.
        pane["panelsState"] = json!({ "logs": {
            "visualisationType": "table",
            "columns": with(LINE),
            "displayedFields": with(BODY),
        }});
    }
    let panes = json!({ "nusku": pane });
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

    const NOW: i64 = 1_800_000_000_000;

    fn loki(warning: u64, down: u64) -> Loki {
        Loki {
            instance: "g".into(),
            source: String::new(),
            query: r#"{app="shop"} |= "ERROR""#.into(),
            minutes: 5,
            warning,
            down,
            format: String::new(),
            fields: Vec::new(),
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
        let outcome = check(&loki(1, 100), &instance(&url), Some("abc"), None, None, NOW).await;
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
            let outcome = check(
                &loki(warning, down),
                &instance(&url),
                Some("a"),
                None,
                None,
                NOW,
            )
            .await;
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
        let outcome = check(&loki(1, 0), &instance(&url), Some("a"), None, None, NOW).await;
        assert_eq!(outcome.state, State::Unknown);
        assert!(outcome.message.contains("parse error at line 1"));
    }

    #[tokio::test]
    async fn makes_up_for_the_time_the_computer_slept() {
        let pieces = r#"{"data":{"resultType":"matrix","result":[{"metric":{},"values":[[1799999100,"2"],[1799999400,"30"],[1800000000,"1"]]}]}}"#;
        let answers = [SOURCES, pieces, COUNT, LINES].map(|body| ("200 OK", body.into()));
        let (url, requests) = serve(answers.into());
        let slept = Some(NOW - 22 * 60_000);
        let outcome = check(&loki(5, 20), &instance(&url), Some("a"), slept, None, NOW).await;
        assert_eq!(outcome.state, State::Down);
        assert_eq!(outcome.message, "30 lines in 5 min");
        assert_eq!(outcome.at, Some(1_799_999_400_000));
        assert_eq!(outcome.read_to, Some(NOW));
        requests.recv().unwrap();
        let range = requests.recv().unwrap();
        // Four pieces cover 20 minutes. The first one ends 15 minutes ago.
        assert!(range.contains("query_range?") && range.contains("step=300s"));
        assert!(range.contains("start=1799999100000000000&end=1800000000000000000"));
        // The two minutes before them. Nothing before those counts again.
        let rest = requests.recv().unwrap();
        assert!(rest.contains("120s") && rest.contains("time=1799998800000000000"));
        let lines = requests.recv().unwrap();
        assert!(lines.contains("start=1799999100000000000&end=1799999400000000000"));
    }

    #[tokio::test]
    async fn a_check_that_is_a_little_late_misses_nothing() {
        let answers = [SOURCES, COUNT].map(|body| ("200 OK", body.into()));
        let (url, requests) = serve(answers.into());
        let since = Some(NOW - 302_000);
        let outcome = check(&loki(100, 0), &instance(&url), Some("a"), since, None, NOW).await;
        assert_eq!((outcome.state, outcome.at), (State::Ok, None));
        // The page is there even if nothing is wrong.
        assert!(outcome.link.unwrap().contains("/explore?"));
        requests.recv().unwrap();
        assert!(requests.recv().unwrap().contains("302s"));
    }

    #[tokio::test]
    async fn confirmed_lines_do_not_count_again() {
        for (confirmed, length) in [(NOW - 40_000, "40s"), (NOW - 900_000, "300s")] {
            let answers = [SOURCES, COUNT].map(|body| ("200 OK", body.into()));
            let (url, requests) = serve(answers.into());
            let since = Some(NOW - 60_000);
            let loki = loki(100, 0);
            check(
                &loki,
                &instance(&url),
                Some("a"),
                since,
                Some(confirmed),
                NOW,
            )
            .await;
            requests.recv().unwrap();
            assert!(requests.recv().unwrap().contains(length));
        }
    }

    #[test]
    fn the_link_carries_the_format() {
        let panes = |loki: &Loki, until: Option<i64>| -> Value {
            let grafana = instance("https://g.example.com/");
            let link = explore(&grafana, "l-1", loki, NOW, until).unwrap();
            let link = Url::parse(&link).unwrap();
            let (_, panes) = link
                .query_pairs()
                .find(|(name, _)| name == "panes")
                .unwrap();
            serde_json::from_str(&panes).unwrap()
        };
        let mut loki = loki(1, 0);
        let plain = panes(&loki, None);
        assert_eq!(plain["nusku"]["range"]["to"], "now");
        assert_eq!(plain["nusku"]["queries"][0]["maxLines"], LINKED);
        assert_eq!(plain["nusku"]["queries"][0]["expr"], loki.query);
        assert!(plain["nusku"].get("panelsState").is_none());

        loki.format = " | logfmt | line_format `{{.msg}}`\n".into();
        loki.fields = vec!["pod".into()];
        let formatted = panes(&loki, Some(NOW + 1));
        assert_eq!(formatted["nusku"]["range"]["to"], (NOW + 1).to_string());
        assert_eq!(
            formatted["nusku"]["queries"][0]["expr"],
            "{app=\"shop\"} |= \"ERROR\"\n| logfmt | line_format `{{.msg}}`"
        );
        assert_eq!(
            formatted["nusku"]["panelsState"]["logs"],
            json!({
                "visualisationType": "table",
                "columns": ["Time", "pod", "Line"],
                "displayedFields": ["Time", "pod", "___LOG_LINE_BODY___"],
            })
        );
    }

    #[tokio::test]
    async fn the_format_is_for_the_lines_and_not_for_the_count() {
        let lines = r#"{"data":{"result":[{"stream":{},"values":[["1","Timeout\n at a.b.C"]]}]}}"#;
        let answers = [SOURCES, COUNT, lines].map(|body| ("200 OK", body.into()));
        let (url, requests) = serve(answers.into());
        let mut loki = loki(1, 0);
        loki.format = "| logfmt".into();
        let outcome = check(&loki, &instance(&url), Some("a"), None, None, NOW).await;
        assert!(outcome.link.unwrap().contains("logfmt"));
        assert_eq!(outcome.details[0].message, "Timeout");
        for with in [false, false, true] {
            assert_eq!(requests.recv().unwrap().contains("logfmt"), with);
        }
    }

    #[tokio::test]
    async fn a_format_that_loki_refuses_leaves_the_lines_as_they_are() {
        let (url, _requests) = serve(vec![
            ("200 OK", SOURCES.into()),
            ("200 OK", COUNT.into()),
            ("400 X", "parse error".into()),
            ("200 OK", LINES.into()),
        ]);
        let mut loki = loki(1, 0);
        loki.format = "| nonsense".into();
        let outcome = check(&loki, &instance(&url), Some("a"), None, None, NOW).await;
        assert_eq!(outcome.details[0].message, "newest");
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
