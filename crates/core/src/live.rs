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

//! The log behind a count of Loki as it grows, through Grafana.

use std::collections::BTreeMap;

use serde_json::Value;
use time::{OffsetDateTime, UtcOffset};

use crate::checks::grafana::get;
use crate::checks::loki::{ask, choose, nanoseconds, nonsense};
use crate::config::{Grafana, Loki};
use crate::lang::t;

/// Lines can be 30 kB long with their stack traces, and Grafana only waits half a minute.
const MOST: usize = 200;
const LEAST: usize = 20;
/// Lines reach Loki a little late. So the end of what was read is read again.
const OVERLAP: i64 = 15_000;
/// How far back it goes, at the start and after the computer slept.
const HOUR: i64 = 60 * 60_000;

/// What was found: the piece of time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub from: i64,
    pub to: i64,
}

/// By time in nanoseconds, then by text. So no line comes twice.
type Lines = BTreeMap<(i64, String), String>;

pub struct Tail {
    instance: Grafana,
    token: Option<String>,
    api: String,
    loki: Loki,
    zone: UtcOffset,
    /// Up to where everything was read.
    read_to: Option<i64>,
    /// Those of the overlap.
    seen: Vec<(i64, String)>,
    limit: usize,
}

impl Tail {
    /// `zone` is the offset of the local time in minutes, east of Greenwich.
    pub async fn open(
        instance: Grafana,
        token: Option<String>,
        loki: Loki,
        zone: i32,
    ) -> Result<Self, String> {
        let list = get(&instance, token.as_deref(), "/api/datasources", &[]).await?;
        let source = choose(&list, &loki.source)?;
        Ok(Self {
            api: format!(
                "/api/datasources/proxy/uid/{}/loki/api/v1/query_range",
                source.uid
            ),
            instance,
            token,
            loki,
            zone: UtcOffset::from_whole_seconds(zone.saturating_mul(60)).unwrap_or(UtcOffset::UTC),
            read_to: None,
            seen: Vec::new(),
            limit: MOST,
        })
    }

    /// The lines that were counted, and then the newest of the whole log.
    pub async fn first(&mut self, found: Option<Found>, now: i64) -> Result<String, String> {
        let counted = match found {
            Some(Found { from, to }) => {
                let query = self.loki.query.clone();
                // The log itself matters more.
                let lines = self.lines(&query, from, to, MOST / 2).await;
                lines.unwrap_or_default()
            }
            None => Lines::new(),
        };
        let newest = match self.next(now).await {
            Ok(newest) => newest,
            // Once more with fewer lines, before the user has to click again.
            Err(_) => self.next(now).await?,
        };
        let start = self.seen.first().map_or(now * 1_000_000, |it| it.0);
        let mut text = String::new();
        let before: Vec<_> = counted.iter().filter(|(key, _)| key.0 < start).collect();
        for ((time, _), line) in &before {
            text += &self.entry(*time, line);
        }
        if !before.is_empty() {
            text += &self.gap(start);
        }
        Ok(text + &newest)
    }

    /// What has come since the last time.
    pub async fn next(&mut self, now: i64) -> Result<String, String> {
        let earliest = now - HOUR;
        let from = self
            .read_to
            .map_or(earliest, |it| (it - OVERLAP).max(earliest));
        let query = selector(&self.loki.query).to_string();
        let limit = self.limit;
        let lines = match self.lines(&query, from, now, limit).await {
            Ok(lines) => {
                self.limit = (limit * 2).min(MOST);
                lines
            }
            Err(error) => {
                // Fewer may still arrive in time.
                self.limit = (self.limit / 3).max(LEAST);
                return Err(error);
            }
        };
        let full = lines.len() >= limit;
        let mut text = String::new();
        if let (Some(read_to), Some(((oldest, _), _))) = (self.read_to, lines.first_key_value()) {
            // Only the newest were fetched, so those in between are missing.
            if (full && *oldest > read_to * 1_000_000) || read_to < earliest {
                text += &self.gap(*oldest);
            }
        }
        for (key, line) in &lines {
            if !self.seen.contains(key) {
                text += &self.entry(key.0, line);
            }
        }
        self.read_to = Some(now);
        self.seen = lines.into_keys().collect();
        Ok(text)
    }

    /// The newest ones of that time.
    async fn lines(&self, query: &str, from: i64, to: i64, limit: usize) -> Result<Lines, String> {
        let token = self.token.as_deref();
        let params = |query: String| {
            [
                ("query", query),
                ("start", nanoseconds(from)),
                ("end", nanoseconds(to)),
                ("limit", limit.to_string()),
                ("direction", "backward".into()),
            ]
        };
        let (query, format) = (query.trim(), self.loki.format.trim());
        let formatted = params(format!("{query}\n{format}").trim().into());
        let mut answer = ask(&self.instance, token, &self.api, &formatted).await;
        // Loki refuses a wrong format at once. Anything else would only fail again.
        if !format.is_empty() && matches!(&answer, Err(error) if error.contains("HTTP 400")) {
            answer = ask(&self.instance, token, &self.api, &params(query.into())).await;
        }
        read(&answer?)
    }

    fn entry(&self, time: i64, line: &str) -> String {
        format!("{} {line}\n", self.clock(time))
    }

    fn gap(&self, time: i64) -> String {
        let text = t(
            "Hier fehlen Zeilen, es sind zu viele. Vollständig in Grafana.",
            "Lines are missing here, there are too many. All of them are in Grafana.",
        );
        self.entry(time, &format!("WARN  [NuskuWatch] {text}"))
    }

    /// The minute of a time as NabuEdit takes it, such as `2027-01-02 15:04`.
    pub fn minute(&self, time: i64) -> String {
        let clock = self.clock(time.saturating_mul(1_000_000));
        clock.replacen('T', " ", 1).chars().take(16).collect()
    }

    /// Such as `2027-01-02T15:04:05.123+01:00`.
    fn clock(&self, time: i64) -> String {
        let at = OffsetDateTime::from_unix_timestamp_nanos(time.into());
        let at = at
            .unwrap_or(OffsetDateTime::UNIX_EPOCH)
            .to_offset(self.zone);
        let (hours, minutes, _) = self.zone.as_hms();
        format!(
            "{}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{}{:02}:{:02}",
            at.year(),
            u8::from(at.month()),
            at.day(),
            at.hour(),
            at.minute(),
            at.second(),
            at.millisecond(),
            if self.zone.is_negative() { '-' } else { '+' },
            hours.abs(),
            minutes.abs()
        )
    }
}

fn read(answer: &[u8]) -> Result<Lines, String> {
    let answer: Value = serde_json::from_slice(answer).map_err(|_| nonsense())?;
    let streams = answer["data"]["result"].as_array().ok_or_else(nonsense)?;
    let mut lines = Lines::new();
    for stream in streams {
        let labels = &stream["stream"];
        let first = |names: &[&str]| names.iter().find_map(|it| labels[*it].as_str());
        let level = first(&["detected_level", "level"]).unwrap_or_default();
        let level = match level.to_uppercase().as_str() {
            "" | "UNKNOWN" => String::new(),
            "WARNING" => "WARN  ".into(),
            level => format!("{level:<5} "),
        };
        let name = first(&["service_name", "app", "container", "pod", "job"]);
        let name = name.map_or(String::new(), |it| format!("[{it}] "));
        for value in stream["values"].as_array().into_iter().flatten() {
            let time = value[0].as_str().and_then(|it| it.parse().ok());
            let time: i64 = time.ok_or_else(nonsense)?;
            let text = value[1].as_str().unwrap_or_default().trim_end();
            let mut rows = text.lines();
            let mut line = format!("{level}{name}{}", rows.next().unwrap_or_default());
            for row in rows {
                // So that it belongs to the entry above.
                let indent = if row.starts_with([' ', '\t']) {
                    ""
                } else {
                    "  "
                };
                line += &format!("\n{indent}{row}");
            }
            lines.insert((time, line.clone()), line);
        }
    }
    Ok(lines)
}

/// Only which logs, not which of their lines: `{app="shop"}` of `{app="shop"} |= "ERROR"`.
fn selector(query: &str) -> &str {
    let query = query.trim();
    let mut quote = None;
    let mut escaped = false;
    for (index, c) in query.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(end) if c == end => quote = None,
            Some(_) => {}
            None if c == '"' || c == '`' => quote = Some(c),
            None if c == '}' && query.starts_with('{') => return &query[..=index],
            None => {}
        }
    }
    query
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::http::tests::serve;
    use serde_json::json;

    const SOURCES: &str = r#"[{"uid":"l-1","name":"Loki","type":"loki"}]"#;
    const NOW: i64 = 1_800_000_000_000;

    fn answer(lines: &[(i64, &str)]) -> (&'static str, String) {
        let values: Vec<_> = lines
            .iter()
            .map(|(time, line)| json!([(time * 1_000_000).to_string(), line]))
            .collect();
        let labels = json!({ "detected_level": "error", "service_name": "shop" });
        let body = json!({ "data": { "result": [{ "stream": labels, "values": values }] } });
        ("200 OK", body.to_string())
    }

    async fn tail(url: String, format: &str) -> Tail {
        let instance = Grafana {
            id: "g".into(),
            name: "g".into(),
            url,
        };
        let loki = serde_json::from_value(json!({
            "instance": "g", "query": "{app=\"shop\"} |= \"ERROR\"", "minutes": 5, "warning": 1, "down": 0, "format": format,
        }));
        Tail::open(instance, Some("a".into()), loki.unwrap(), 60)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn goes_on_without_showing_a_line_twice() {
        let (url, requests) = serve(vec![
            ("200 OK", SOURCES.into()),
            answer(&[(NOW - 5_000, "b"), (NOW - 9_000, "a\nat x")]),
            answer(&[
                (NOW - 5_000, "b"),
                (NOW - 4_000, "late"),
                (NOW + 1_000, "c"),
            ]),
        ]);
        let mut tail = tail(url, "").await;
        assert_eq!(tail.minute(NOW), "2027-01-15 09:00");
        let first = tail.first(None, NOW).await.unwrap();
        assert_eq!(
            first,
            "2027-01-15T08:59:51.000+01:00 ERROR [shop] a\n  at x\n2027-01-15T08:59:55.000+01:00 ERROR [shop] b\n"
        );
        let next = tail.next(NOW + 5_000).await.unwrap();
        let ends: Vec<_> = next
            .lines()
            .map(|it| it.rsplit(' ').next().unwrap())
            .collect();
        assert_eq!(ends, ["late", "c"]);
        requests.recv().unwrap();
        // The whole log, not only the lines that count.
        assert!(!requests.recv().unwrap().contains("ERROR"));
        let start = format!("start={}", nanoseconds(NOW - OVERLAP));
        assert!(requests.recv().unwrap().contains(&start));
    }

    #[tokio::test]
    async fn begins_with_what_was_found() {
        let (url, requests) = serve(vec![
            ("200 OK", SOURCES.into()),
            answer(&[(NOW - 9 * HOUR, "found")]),
            ("504 X", String::new()),
            answer(&[(NOW - 1_000, "newest")]),
        ]);
        let found = Found {
            from: NOW - 10 * HOUR,
            to: NOW - 9 * HOUR,
        };
        let text = tail(url, "").await.first(Some(found), NOW).await.unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert!(
            lines[0].ends_with("found")
                && lines[1].contains("[NuskuWatch]")
                && lines[2].ends_with("newest")
        );
        assert_eq!(lines.len(), 3);
        requests.recv().unwrap();
        assert!(requests.recv().unwrap().contains("ERROR"));
    }

    #[tokio::test]
    async fn says_where_lines_are_missing_and_asks_for_fewer_after_a_failure() {
        let many: Vec<_> = (0..MOST as i64).map(|it| (NOW + 2_000 + it, "x")).collect();
        let (url, requests) = serve(vec![
            ("200 OK", SOURCES.into()),
            answer(&[]),
            answer(&many),
            ("504 X", String::new()),
            answer(&[]),
        ]);
        let mut tail = tail(url, "").await;
        assert_eq!(tail.next(NOW).await.unwrap(), "");
        let text = tail.next(NOW + 5_000).await.unwrap();
        assert!(text.lines().next().unwrap().contains("[NuskuWatch]"));
        assert_eq!(text.lines().count(), MOST + 1);
        assert!(tail.next(NOW + 10_000).await.is_err());
        tail.next(NOW + 15_000).await.unwrap();
        let last = requests.iter().last().unwrap();
        assert!(last.contains("limit=66"), "{last}");
        // What failed is asked for again.
        let start = format!("start={}", nanoseconds(NOW + 5_000 - OVERLAP));
        assert!(last.contains(&start));
    }

    #[tokio::test]
    async fn does_without_a_format_that_loki_refuses() {
        let (url, _requests) = serve(vec![
            ("200 OK", SOURCES.into()),
            ("400 X", "parse error".into()),
            answer(&[(NOW, "plain")]),
        ]);
        let text = tail(url, "| nonsense").await.next(NOW).await.unwrap();
        assert!(text.ends_with("plain\n"));
    }

    #[test]
    fn finds_which_logs_are_meant() {
        for (query, wanted) in [
            (r#" {a="x"} |= "y" "#, r#"{a="x"}"#),
            (r#"{a=~"x{2}\"}",b=`}`} | json"#, r#"{a=~"x{2}\"}",b=`}`}"#),
            ("# why\n{a=\"x\"}", "# why\n{a=\"x\"}"),
        ] {
            assert_eq!(selector(query), wanted);
        }
    }
}
