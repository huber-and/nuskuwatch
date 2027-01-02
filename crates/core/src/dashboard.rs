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

//! The charts of a Grafana dashboard, for a closer look at a system.
//!
//! Only what Prometheus answers and what can be shown as lines or as single values, and the log lines of Loki. The data
//! comes through the data sources of Grafana, which a token with the role "Viewer" may read.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use reqwest::Url;
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::checks::grafana::get;
use crate::config::Grafana;
use crate::lang::t;

/// Questions to Grafana at the same time.
const AT_ONCE: usize = 4;
const MAX_PANELS: usize = 40;
/// More lines than colours that can be told apart help nobody.
const MAX_SERIES: usize = 8;
/// Points of one line.
const POINTS: i64 = 200;
const MIN_STEP: i64 = 15;
const MINUTE: i64 = 60;
const DAY: i64 = 24 * 60 * MINUTE;
const LONGEST: i64 = 30 * DAY;
/// For a dashboard that says nothing about it.
const USUAL_REFRESH: i64 = MINUTE;
/// Grafana does not go below it either, unless it is told to.
const MIN_REFRESH: i64 = 5;
/// How often a time is looked at again while it passes. A week does not change within seconds, but is a lot to read.
const LOOKS: i64 = 720;
/// Log lines of one panel.
const MAX_ROWS: usize = 50;
const MAX_MESSAGE: usize = 500;
const MAX_DETAIL: usize = 6000;
const ALL: &str = ".*";

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub title: String,
    /// Seconds since 1970.
    pub from: i64,
    pub to: i64,
    /// Seconds until the dashboard wants to be asked again.
    pub refresh: i64,
    pub panels: Vec<Panel>,
    /// Titles of what cannot be shown here.
    pub skipped: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Lines,
    Stat,
    Log,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Panel {
    pub title: String,
    pub kind: Kind,
    /// Of 24 columns.
    pub width: u64,
    /// As Grafana calls it, such as `bytes`.
    pub unit: String,
    pub decimals: Option<u64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// How to get one value out of many, such as `lastNotNull`.
    pub calc: String,
    pub steps: Vec<Step>,
    /// Seconds between two points. A larger distance is a gap.
    pub step: i64,
    pub series: Vec<Series>,
    /// The newest first.
    pub rows: Vec<Row>,
    /// How many lines there are beyond those. Of a log, only that there are some.
    pub more: usize,
    pub error: Option<String>,
}

/// From this value on, the colour applies.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    pub value: Option<f64>,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Series {
    pub name: String,
    /// Seconds since 1970 and the value.
    pub points: Vec<(i64, f64)>,
}

/// A line of a log.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    /// Milliseconds since 1970.
    pub time: i64,
    /// As the log says it, such as `WARN`. May be empty.
    pub level: String,
    pub service: String,
    pub message: String,
    /// What else there is to read, such as a stack trace.
    pub detail: String,
}

/// What the address of a dashboard says.
#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    uid: String,
    /// Such as `var-cluster`.
    params: Vec<(String, String)>,
}

/// One question of a panel.
struct Query {
    panel: usize,
    source: String,
    expression: String,
    legend: String,
    step: i64,
    log: bool,
}

enum Answer {
    Series(Vec<Series>),
    Rows(Vec<Row>),
}

/// The instance a dashboard belongs to, and what is asked for.
pub fn address<'a>(link: &str, instances: &'a [Grafana]) -> Result<(&'a Grafana, Address), String> {
    let wrong = || {
        t(
            "Das ist kein Dashboard einer eingetragenen Grafana-Instanz",
            "That is no dashboard of a known Grafana instance",
        )
        .to_string()
    };
    let link = Url::parse(link.trim()).map_err(|_| wrong())?;
    instances
        .iter()
        .find_map(|instance| {
            let base = Url::parse(&instance.url).ok()?;
            if base.origin() != link.origin() {
                return None;
            }
            let path = link
                .path()
                .strip_prefix(base.path().trim_end_matches('/'))?;
            let uid = path.strip_prefix("/d/")?.split('/').next()?;
            let params = link.query_pairs().into_owned().collect();
            is_plain(uid).then(|| {
                let uid = uid.into();
                (instance, Address { uid, params })
            })
        })
        .ok_or_else(wrong)
}

/// The page of Grafana for the last `span` seconds.
pub fn page(link: &str, instances: &[Grafana], span: i64) -> Option<String> {
    address(link, instances).ok()?;
    let mut url = Url::parse(link.trim()).ok()?;
    let kept: Vec<_> = url.query_pairs().into_owned().collect();
    let kept = kept
        .iter()
        .filter(|(name, _)| name != "from" && name != "to");
    url.query_pairs_mut()
        .clear()
        .extend_pairs(kept)
        .append_pair("from", &format!("now-{}s", span.max(60)))
        .append_pair("to", "now");
    Some(url.into())
}

/// It becomes part of a path.
fn is_plain(uid: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    !uid.is_empty() && uid.chars().all(plain)
}

/// The last `span` seconds until `now`.
pub async fn load(
    address: &Address,
    instance: &Grafana,
    token: Option<&str>,
    span: i64,
    now: i64,
) -> Result<Dashboard, String> {
    let path = format!("/api/dashboards/uid/{}", address.uid);
    let answer = get(instance, token, &path, &[]).await?;
    let answer: Value = serde_json::from_slice(&answer).map_err(|_| nonsense())?;
    let (mut dashboard, queries) = read(&answer["dashboard"], address, span, now)?;

    let gate = Arc::new(Semaphore::new(AT_ONCE));
    let mut running = JoinSet::new();
    for (index, query) in queries.into_iter().enumerate() {
        let (gate, instance) = (gate.clone(), instance.clone());
        let token = token.map(str::to_string);
        let (from, to) = (dashboard.from, dashboard.to);
        running.spawn(async move {
            let _turn = gate.acquire().await;
            let found = ask(&query, &instance, token.as_deref(), from, to).await;
            (index, query.panel, found)
        });
    }
    let mut answers = Vec::new();
    while let Some(answer) = running.join_next().await {
        answers.push(answer.map_err(|error| error.to_string())?);
    }
    // In the order of the dashboard, not in that of the answers.
    answers.sort_by_key(|(index, ..)| *index);
    for (_, panel, found) in answers {
        let panel = &mut dashboard.panels[panel];
        match found {
            Ok(Answer::Series(series)) => panel.series.extend(series),
            Ok(Answer::Rows(rows)) => panel.rows.extend(rows),
            Err(error) => panel.error = Some(error),
        }
    }
    for panel in &mut dashboard.panels {
        panel.more = if panel.kind == Kind::Log {
            keep_newest(&mut panel.rows)
        } else {
            keep_highest(&mut panel.series)
        };
    }
    Ok(dashboard)
}

fn nonsense() -> String {
    t(
        "Grafana hat unverständlich geantwortet",
        "Grafana gave an answer that makes no sense",
    )
    .into()
}

/// Returns how many were dropped.
fn keep_highest(series: &mut Vec<Series>) -> usize {
    let more = series.len().saturating_sub(MAX_SERIES);
    if more > 0 {
        let highest = |it: &Series| {
            let values = it.points.iter().map(|(_, value)| *value);
            values.fold(f64::NEG_INFINITY, f64::max)
        };
        series.sort_by(|a, b| highest(b).total_cmp(&highest(a)));
        series.truncate(MAX_SERIES);
    }
    more
}

/// Returns how many were dropped.
fn keep_newest(rows: &mut Vec<Row>) -> usize {
    rows.sort_by_key(|it| std::cmp::Reverse(it.time));
    let more = rows.len().saturating_sub(MAX_ROWS);
    rows.truncate(MAX_ROWS);
    more
}

async fn ask(
    query: &Query,
    instance: &Grafana,
    token: Option<&str>,
    from: i64,
    to: i64,
) -> Result<Answer, String> {
    if query.log {
        let path = format!(
            "/api/datasources/proxy/uid/{}/loki/api/v1/query_range",
            query.source
        );
        let params = [
            ("query", query.expression.as_str()),
            ("start", &format!("{from}000000000")),
            ("end", &format!("{to}000000000")),
            // One more, to know whether there is more.
            ("limit", &(MAX_ROWS + 1).to_string()),
            ("direction", "backward"),
        ];
        return rows_in(&get(instance, token, &path, &params).await?).map(Answer::Rows);
    }
    let path = format!(
        "/api/datasources/proxy/uid/{}/api/v1/query_range",
        query.source
    );
    let step = query.step;
    // On the same points every time, so that a line does not tremble.
    let (start, end) = (from / step * step, to / step * step);
    let params = [
        ("query", query.expression.as_str()),
        ("start", &start.to_string()),
        ("end", &end.to_string()),
        ("step", &step.to_string()),
    ];
    let answer = get(instance, token, &path, &params).await?;
    series_in(&answer, &query.legend).map(Answer::Series)
}

fn rows_in(answer: &[u8]) -> Result<Vec<Row>, String> {
    let answer: Value = serde_json::from_slice(answer).map_err(|_| nonsense())?;
    let data = &answer["data"];
    let streams = data["result"].as_array().ok_or_else(nonsense)?;
    if data["resultType"] != "streams" {
        return Err(t(
            "Diese Abfrage liefert keine Logzeilen",
            "This query gives no log lines",
        )
        .into());
    }
    let mut rows = Vec::new();
    for stream in streams {
        // What the query took out of the line is here, too.
        let label = |names: &[&str]| {
            let mut found = names.iter().map(|name| stream["stream"][*name].as_str());
            let found = found.find_map(|it| it.map(str::trim).filter(|it| !it.is_empty()));
            found.unwrap_or_default().to_string()
        };
        let level = label(&["level", "detected_level", "severity"]);
        let service = label(&["service_name", "app", "container", "job"]);
        let message = label(&["msg", "message"]);
        let trace = label(&["stack_trace", "exception", "error"]);
        for value in stream["values"].as_array().into_iter().flatten() {
            let time: Option<i64> = value[0].as_str().and_then(|it| it.parse().ok());
            let line = value[1].as_str().unwrap_or_default().trim();
            let whole = if message.is_empty() { line } else { &message };
            let first = whole.lines().next().unwrap_or_default();
            let short: String = first.chars().take(MAX_MESSAGE).collect();
            let mut detail = trace.clone();
            if short.len() < whole.len() {
                detail = format!("{whole}\n{trace}").trim().into();
            }
            rows.push(Row {
                time: time.unwrap_or_default() / 1_000_000,
                level: level.clone(),
                service: service.clone(),
                message: short,
                detail: detail.chars().take(MAX_DETAIL).collect(),
            });
        }
    }
    Ok(rows)
}

fn series_in(answer: &[u8], legend: &str) -> Result<Vec<Series>, String> {
    let answer: Value = serde_json::from_slice(answer).map_err(|_| nonsense())?;
    let result = answer["data"]["result"].as_array().ok_or_else(nonsense)?;
    let point = |point: &Value| {
        let value: f64 = point[1].as_str()?.parse().ok()?;
        value
            .is_finite()
            .then_some((point[0].as_f64()? as i64, value))
    };
    let series = result.iter().map(|it| {
        let labels: BTreeMap<&str, &str> = it["metric"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, value)| Some((name.as_str(), value.as_str()?)))
            .collect();
        let points = it["values"].as_array().into_iter().flatten();
        Series {
            name: name_of(&labels, legend),
            points: points.filter_map(point).collect(),
        }
    });
    Ok(series.filter(|it| !it.points.is_empty()).collect())
}

/// The legend with the labels filled in. Without one, the labels themselves.
fn name_of(labels: &BTreeMap<&str, &str>, legend: &str) -> String {
    if legend.is_empty() || legend == "__auto" {
        let values = labels.iter().filter(|(name, _)| **name != "__name__");
        let values: Vec<&str> = values.map(|(_, value)| *value).collect();
        return values.join(" · ");
    }
    let mut name = String::new();
    let mut rest = legend;
    while let Some((before, after)) = rest.split_once("{{") {
        name.push_str(before);
        let Some((label, after)) = after.split_once("}}") else {
            break;
        };
        name.push_str(labels.get(label.trim()).unwrap_or(&""));
        rest = after;
    }
    name + rest
}

/// The panels, still without data, and what to ask for them.
fn read(
    dashboard: &Value,
    address: &Address,
    span: i64,
    now: i64,
) -> Result<(Dashboard, Vec<Query>), String> {
    let panels = dashboard["panels"].as_array().ok_or_else(|| {
        t(
            "Dieses Dashboard hat einen unbekannten Aufbau",
            "This dashboard is built in an unknown way",
        )
    })?;
    let span = span.clamp(5 * MINUTE, LONGEST);
    let param = |name: &str| {
        let mut found = address.params.iter().filter(|(key, _)| key == name);
        found.next().map(|(_, value)| value.as_str())
    };
    let refresh = param("refresh").or(dashboard["refresh"].as_str());
    let refresh = refresh.and_then(seconds).unwrap_or(USUAL_REFRESH);
    let variables = variables(&dashboard["templating"]["list"], &address.params);

    // The panels of a row that is folded are inside of it.
    let mut flat: Vec<&Value> = Vec::new();
    for panel in panels {
        if panel["type"] == "row" {
            flat.extend(panel["panels"].as_array().into_iter().flatten());
        } else {
            flat.push(panel);
        }
    }
    let place = |panel: &&Value| {
        let at = |name: &str| panel["gridPos"][name].as_u64().unwrap_or(0);
        (at("y"), at("x"))
    };
    flat.sort_by_key(place);

    let mut found = Dashboard {
        title: text(&dashboard["title"]),
        from: now - span,
        to: now,
        refresh: refresh.max(MIN_REFRESH).max(span / LOOKS),
        panels: Vec::new(),
        skipped: Vec::new(),
    };
    let mut queries = Vec::new();
    for panel in flat {
        let title = fill(&text(&panel["title"]), &|name| variables.get(name).cloned());
        let kind = match panel["type"].as_str().unwrap_or_default() {
            "timeseries" | "graph" => Some(Kind::Lines),
            "stat" | "gauge" | "bargauge" | "singlestat" => Some(Kind::Stat),
            "logs" | "table" => Some(Kind::Log),
            // Nothing to see there but text.
            "text" => continue,
            _ => None,
        };
        let index = found.panels.len();
        let asked = queries_of(panel, index, &variables, span, kind == Some(Kind::Log));
        let (Some(kind), false, true) = (kind, asked.is_empty(), index < MAX_PANELS) else {
            found.skipped.push(title);
            continue;
        };
        let defaults = &panel["fieldConfig"]["defaults"];
        let steps = defaults["thresholds"]["steps"].as_array();
        found.panels.push(Panel {
            title,
            kind,
            width: panel["gridPos"]["w"].as_u64().unwrap_or(12).clamp(1, 24),
            unit: text(&defaults["unit"]),
            decimals: defaults["decimals"].as_u64(),
            min: defaults["min"].as_f64(),
            max: defaults["max"].as_f64(),
            calc: text(&panel["options"]["reduceOptions"]["calcs"][0]),
            steps: steps
                .into_iter()
                .flatten()
                // Shares of a maximum mean something else.
                .filter(|_| defaults["thresholds"]["mode"] != "percentage")
                .map(|step| Step {
                    value: step["value"].as_f64(),
                    color: text(&step["color"]),
                })
                .collect(),
            step: asked.iter().map(|it| it.step).max().unwrap_or(MINUTE),
            series: Vec::new(),
            rows: Vec::new(),
            more: 0,
            error: None,
        });
        queries.extend(asked);
    }
    Ok((found, queries))
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().into()
}

/// What a panel asks Prometheus, or Loki for a `log`.
fn queries_of(
    panel: &Value,
    index: usize,
    variables: &HashMap<String, String>,
    span: i64,
    log: bool,
) -> Vec<Query> {
    let targets = panel["targets"].as_array().into_iter().flatten();
    let query = |target: &Value| {
        if target["hide"] == true {
            return None;
        }
        let own = &target["datasource"];
        let source = if own["type"].is_string() {
            own
        } else {
            &panel["datasource"]
        };
        if source["type"] != if log { "loki" } else { "prometheus" } {
            return None;
        }
        let source = fill(source["uid"].as_str()?, &|name| {
            variables.get(name).cloned()
        });
        let expression = target["expr"].as_str().filter(|it| !it.trim().is_empty())?;
        if !is_plain(&source) {
            return None;
        }
        let wanted = |value: &Value| value.as_str().and_then(seconds);
        let least = wanted(&target["interval"]).or_else(|| wanted(&panel["interval"]));
        let step = (span / POINTS).max(least.unwrap_or(MIN_STEP)).max(MIN_STEP);
        let scrape = least.unwrap_or(MINUTE);
        let value = |name: &str| {
            Some(match name {
                "__interval" => format!("{step}s"),
                "__interval_ms" => (step * 1000).to_string(),
                "__rate_interval" => format!("{}s", (step + scrape).max(4 * scrape)),
                "__range" => format!("{span}s"),
                "__range_s" => span.to_string(),
                "__range_ms" => (span * 1000).to_string(),
                _ => return variables.get(name).cloned(),
            })
        };
        Some(Query {
            panel: index,
            source,
            expression: fill(expression, &value),
            legend: fill(&text(&target["legendFormat"]), &value),
            step,
            log,
        })
    };
    targets.filter_map(query).collect()
}

/// The variables of a dashboard as its queries need them. The address goes before what was stored.
fn variables(list: &Value, params: &[(String, String)]) -> HashMap<String, String> {
    let value = |variable: &Value| -> Option<(String, String)> {
        let name = variable["name"].as_str()?;
        let key = format!("var-{name}");
        let given = params.iter().filter(|(it, _)| *it == key);
        let mut chosen: Vec<String> = given.map(|(_, value)| value.clone()).collect();
        if chosen.is_empty() {
            let current = &variable["current"]["value"];
            chosen = match current {
                Value::String(value) => vec![value.clone()],
                Value::Array(values) => values.iter().map(text).collect(),
                _ => Vec::new(),
            };
        }
        chosen.retain(|it| !it.is_empty());
        if chosen.is_empty() {
            chosen.extend(match variable["type"].as_str() {
                Some("constant" | "textbox") => variable["query"].as_str().map(Into::into),
                Some("query") => Some("$__all".into()),
                _ => None,
            });
        }
        let several = variable["multi"] == true || variable["includeAll"] == true;
        let filled = match chosen.as_slice() {
            it if it.iter().any(|it| it == "$__all" || it == "All") => {
                let all = text(&variable["allValue"]);
                if all.is_empty() {
                    ALL.into()
                } else {
                    all
                }
            }
            [only] if several => escape(only),
            [only] => only.clone(),
            some => {
                let some: Vec<String> = some.iter().map(|it| escape(it)).collect();
                format!("({})", some.join("|"))
            }
        };
        Some((name.into(), filled))
    };
    let list = list.as_array().into_iter().flatten();
    list.filter_map(value).collect()
}

/// For a regular expression within a string of PromQL.
fn escape(value: &str) -> String {
    let mut escaped = String::new();
    for c in value.chars() {
        if r"\^$.*+?()[]{}|".contains(c) {
            escaped.push_str(r"\\");
        }
        escaped.push(c);
    }
    escaped
}

/// Of an expression. Much more than Grafana takes.
const EXPRESSION: usize = 256 * 1024;

/// Fills in `$name`, `${name}`, `${name:format}` and `[[name]]`. What is not known stays.
fn fill(text: &str, value: &dyn Fn(&str) -> Option<String>) -> String {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut filled = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['$', '[']) {
        // A long value that is used again and again would grow without end.
        if filled.len() > EXPRESSION {
            return filled;
        }
        filled.push_str(&rest[..at]);
        rest = &rest[at..];
        let braces = |open: &str, close: &str| {
            let inside = rest.strip_prefix(open)?;
            let end = inside.find(close)?;
            let name = inside[..end].split(':').next()?;
            Some((name, open.len() + end + close.len()))
        };
        let plain = || {
            let name = rest.strip_prefix('$')?;
            let end = name.find(|c| !word(c)).unwrap_or(name.len());
            Some((&name[..end], end + 1))
        };
        let found = braces("${", "}").or_else(|| braces("[[", "]]"));
        let found = found.or_else(plain);
        let known = found.and_then(|(name, length)| Some((value(name)?, length)));
        let length = if let Some((value, length)) = known {
            filled.push_str(&value);
            length
        } else {
            filled.push_str(&rest[..1]);
            1
        };
        rest = &rest[length..];
    }
    filled + rest
}

/// `90s`, `5m`, `6h`, `7d` or `2w`.
fn seconds(text: &str) -> Option<i64> {
    let text = text.trim().trim_start_matches('>');
    let unit = text.chars().last()?;
    let number: i64 = text[..text.len() - unit.len_utf8()].parse().ok()?;
    let length = match unit {
        's' => 1,
        'm' => MINUTE,
        'h' => 60 * MINUTE,
        'd' => DAY,
        'w' => 7 * DAY,
        _ => return None,
    };
    number.checked_mul(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_know_every_field() {
        let panel = |kind, full: bool| Panel {
            title: "a".into(),
            kind,
            width: 12,
            unit: "bytes".into(),
            decimals: full.then_some(1),
            min: full.then_some(0.5),
            max: full.then_some(1.5),
            calc: "last".into(),
            steps: vec![Step {
                value: full.then_some(2.5),
                color: "red".into(),
            }],
            step: 30,
            series: vec![Series {
                name: "b".into(),
                points: vec![(1, 2.5)],
            }],
            rows: vec![Row {
                time: 1,
                level: "WARN".into(),
                service: "c".into(),
                message: "d".into(),
                detail: "e".into(),
            }],
            more: 3,
            error: full.then(|| "f".into()),
        };
        let charts = Dashboard {
            title: "g".into(),
            from: 1,
            to: 2,
            refresh: 30,
            panels: vec![
                panel(Kind::Lines, true),
                panel(Kind::Stat, false),
                panel(Kind::Log, false),
            ],
            skipped: vec!["h".into()],
        };
        crate::tests::sample("Charts", &[charts]);
    }
    use crate::checks::http::tests::serve;

    const NOW: i64 = 1_800_000_000;

    const DASHBOARD: &str = r#"{"dashboard":{"title":"Queue","refresh":"30s",
      "templating":{"list":[
        {"name":"cluster","type":"query","multi":true,"includeAll":true,"allValue":".*","current":{"value":["$__all"]}},
        {"name":"app","type":"constant","query":"shop"}]},
      "panels":[
        {"type":"table","title":"Rows","gridPos":{"x":0,"y":9,"w":24}},
        {"type":"row","title":"More","gridPos":{"y":8},"panels":[
          {"type":"timeseries","title":"Rate of $app","gridPos":{"x":0,"y":8,"w":12},"datasource":{"type":"prometheus","uid":"prom"},
           "fieldConfig":{"defaults":{"unit":"cps","min":0}},
           "targets":[{"expr":"rate(sent{cluster=~\"$cluster\"}[$__rate_interval])","legendFormat":"{{stream}}","interval":"1m"},
                      {"expr":"hidden","hide":true}]}]},
        {"type":"stat","title":"Used","gridPos":{"x":4,"y":0,"w":4},"datasource":{"type":"prometheus","uid":"prom"},
         "fieldConfig":{"defaults":{"unit":"percentunit","thresholds":{"mode":"absolute","steps":[{"color":"green","value":null},{"color":"red","value":0.8}]}}},
         "options":{"reduceOptions":{"calcs":["lastNotNull"]}},
         "targets":[{"expr":"used[$__range]"}]},
        {"type":"timeseries","title":"Logs","gridPos":{"x":0,"y":1,"w":4},"datasource":{"type":"loki","uid":"l"},"targets":[{"expr":"x"}]}]}}"#;

    const LOG: &str = r#"{"dashboard":{"title":"Shop","refresh":"5s",
      "templating":{"list":[{"name":"app","type":"constant","query":"shop"}]},
      "panels":[{"type":"table","title":"Logging","gridPos":{"x":0,"y":0,"w":24},"datasource":{"type":"loki","uid":"loki"},
        "targets":[{"expr":"{app=\"$app\"} | logfmt | level =~ `WARN|ERROR`"}]}]}}"#;

    fn instance(url: &str) -> Grafana {
        Grafana {
            id: "g".into(),
            name: "g".into(),
            url: url.into(),
        }
    }

    #[test]
    fn finds_the_instance_of_a_dashboard() {
        let known = [
            instance("https://a.example.com"),
            instance("https://b.example.com/grafana/"),
        ];
        let (found, asked) = address("https://a.example.com/d/nats", &known).unwrap();
        assert_eq!((found, asked.uid.as_str()), (&known[0], "nats"));
        let link = "https://b.example.com/grafana/d/x-1/name?var-cluster=a&from=now-1h";
        let (found, asked) = address(link, &known).unwrap();
        assert_eq!((found, asked.uid.as_str()), (&known[1], "x-1"));
        assert_eq!(asked.params[0], ("var-cluster".into(), "a".into()));
        for link in [
            "https://evil.example.com/d/nats",
            "https://a.example.com.evil.com/d/nats",
            "https://a.example.com/explore",
            "https://a.example.com/d/a%2Fb",
            "https://b.example.com/d/nats",
            "nats",
        ] {
            assert!(address(link, &known).is_err(), "{link}");
        }
    }

    #[tokio::test]
    async fn loads_what_can_be_shown() {
        let data = r#"{"data":{"result":[{"metric":{"stream":"orders"},"values":[[1799999940,"1.5"],[1800000000,"NaN"]]}]}}"#;
        let answers = [DASHBOARD, data, data].map(|body| ("200 OK", body.into()));
        let (url, requests) = serve(answers.into());
        let instance = instance(&url);
        let link = format!("{url}/d/queue");
        let (_, asked) = address(&link, std::slice::from_ref(&instance)).unwrap();
        let found = load(&asked, &instance, Some("abc"), 21_600, NOW)
            .await
            .unwrap();
        assert_eq!((found.title.as_str(), found.from), ("Queue", NOW - 21_600));
        assert_eq!(found.refresh, 30);
        // From top to bottom.
        let titles: Vec<_> = found.panels.iter().map(|it| it.title.as_str()).collect();
        assert_eq!(titles, ["Used", "Rate of shop"]);
        assert_eq!(found.skipped, ["Logs", "Rows"]);
        let [used, rate] = found.panels.as_slice() else {
            unreachable!()
        };
        assert_eq!((used.kind, used.steps.len()), (Kind::Stat, 2));
        assert_eq!((rate.kind, rate.step), (Kind::Lines, 108));
        assert_eq!(rate.series[0].name, "orders");
        assert_eq!(rate.series[0].points, [(1_799_999_940, 1.5)]);

        assert!(requests
            .recv()
            .unwrap()
            .starts_with("GET /api/dashboards/uid/queue "));
        let mut asked: Vec<String> = (0..2).map(|_| requests.recv().unwrap()).collect();
        asked.sort();
        let path = "GET /api/datasources/proxy/uid/prom/api/v1/query_range?query=";
        assert!(asked.iter().all(|it| it.starts_with(path)));
        assert!(asked[0].contains("rate%28sent%7Bcluster%3D%7E%22.*%22%7D%5B240s%5D%29"));
        assert!(asked[1].contains("used%5B21600s%5D"));
    }

    #[tokio::test]
    async fn reads_the_lines_of_a_log() {
        let lines = r#"{"data":{"resultType":"streams","result":[
          {"stream":{"app":"shop","level":"WARN","msg":"Slow"},"values":[["1799999000000000000","level=WARN msg=Slow"]]},
          {"stream":{"app":"shop","level":"ERROR","msg":"Broken\nbadly","stack_trace":"at x"},"values":[["1799999500000000000","…"]]},
          {"stream":{"job":"j"},"values":[["1799999200000000000"," plain "]]}]}}"#;
        let (url, requests) = serve(vec![("200 OK", LOG.into()), ("200 OK", lines.into())]);
        let asked = Address {
            uid: "shop".into(),
            params: Vec::new(),
        };
        let found = load(&asked, &instance(&url), Some("a"), 86_400, NOW)
            .await
            .unwrap();
        // A day is not read every five seconds.
        assert_eq!((found.refresh, found.skipped.len()), (120, 0));
        let panel = &found.panels[0];
        assert_eq!((panel.kind, panel.more), (Kind::Log, 0));
        let rows = panel.rows.iter();
        let rows: Vec<_> = rows
            .map(|it| (it.level.as_str(), it.message.as_str(), it.detail.as_str()))
            .collect();
        let broken = ("ERROR", "Broken", "Broken\nbadly\nat x");
        assert_eq!(rows, [broken, ("", "plain", ""), ("WARN", "Slow", "")]);
        assert_eq!(panel.rows[0].time, 1_799_999_500_000);
        assert_eq!(panel.rows[1].service, "j");

        requests.recv().unwrap();
        let asked = requests.recv().unwrap();
        assert!(asked.starts_with("GET /api/datasources/proxy/uid/loki/loki/api/v1/query_range?"));
        assert!(asked.contains("shop%22%7D") && asked.contains("&limit=51&direction=backward"));
        // Numbers over time are something else.
        assert!(rows_in(br#"{"data":{"resultType":"matrix","result":[]}}"#).is_err());
    }

    #[test]
    fn keeps_the_newest_lines() {
        let row = |time| Row {
            time,
            level: String::new(),
            service: String::new(),
            message: String::new(),
            detail: String::new(),
        };
        let mut rows: Vec<_> = (0..51).map(row).collect();
        assert_eq!((keep_newest(&mut rows), rows.len()), (1, MAX_ROWS));
        assert_eq!(rows[0].time, 50);
    }

    #[tokio::test]
    async fn a_question_that_fails_costs_only_its_panel() {
        let (url, _requests) = serve(vec![
            ("200 OK", DASHBOARD.into()),
            ("400 X", "parse error".into()),
            ("400 X", "parse error".into()),
        ]);
        let asked = Address {
            uid: "queue".into(),
            params: Vec::new(),
        };
        let found = load(&asked, &instance(&url), Some("a"), 3600, NOW)
            .await
            .unwrap();
        assert!(found.panels[0]
            .error
            .as_deref()
            .unwrap()
            .contains("parse error"));
        // Grafana could one day answer in a new way.
        assert!(read(&Value::Null, &asked, 3600, NOW).is_err());
    }

    #[test]
    fn fills_in_variables() {
        let list = serde_json::json!([
            { "name": "a", "multi": true, "current": { "value": ["x.1", "y"] } },
            { "name": "b", "includeAll": true, "current": { "value": "one+" } },
            { "name": "c", "type": "query" },
            { "name": "d", "current": { "value": "plain.text" } },
        ]);
        let known = variables(&list, &[("var-d".into(), "given".into())]);
        let filled = |text: &str| fill(text, &|name| known.get(name).cloned());
        assert_eq!(filled("$a|${b:regex}"), r"(x\\.1|y)|one\\+");
        assert_eq!(filled("[[c]] ${d}s $e [5m] ü$"), ".* givens $e [5m] ü$");
    }

    #[test]
    fn reads_times_and_names() {
        let refresh = |stored: &str, params: &[(String, String)]| {
            let asked = Address {
                uid: "x".into(),
                params: params.to_vec(),
            };
            let dashboard = serde_json::json!({ "panels": [], "refresh": stored });
            read(&dashboard, &asked, 1, NOW).unwrap().0.refresh
        };
        assert_eq!(refresh("5m", &[]), 300);
        assert_eq!(refresh("1s", &[]), MIN_REFRESH);
        // Off or "auto".
        assert_eq!(refresh("", &[]), USUAL_REFRESH);
        assert_eq!(refresh("5m", &[("refresh".into(), "10s".into())]), 10);
        assert_eq!(seconds("6h"), Some(21_600));
        assert_eq!(seconds("1ü"), None);
        let labels = BTreeMap::from([("__name__", "up"), ("job", "x"), ("pod", "p")]);
        assert_eq!(name_of(&labels, "{{ job }} on {{pod}}{{no}}!"), "x on p!");
        assert_eq!(name_of(&labels, "__auto"), "x · p");
    }

    #[test]
    fn keeps_the_highest_lines() {
        let line = |value: i32| Series {
            name: value.to_string(),
            points: vec![(1, value.into())],
        };
        let mut few: Vec<_> = (0..3).map(line).collect();
        assert_eq!((keep_highest(&mut few), few[0].name.as_str()), (0, "0"));
        let mut many: Vec<_> = (0..10).map(line).collect();
        assert_eq!((keep_highest(&mut many), many.len()), (2, 8));
        assert_eq!(many[0].name, "9");
    }

    #[test]
    fn the_page_shows_the_same_time() {
        let instances = [Grafana {
            id: "g".into(),
            name: "G".into(),
            url: "https://g.example.com".into(),
        }];
        let link = "https://g.example.com/d/abc/shop?var-ns=a&from=now-6h&to=now";
        assert_eq!(
            page(link, &instances, 3600).unwrap(),
            "https://g.example.com/d/abc/shop?var-ns=a&from=now-3600s&to=now"
        );
        assert_eq!(
            page("https://other.example.com/d/abc", &instances, 60),
            None
        );
    }
}
