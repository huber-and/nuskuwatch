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

//! The configuration in `config.json`. It holds no secrets, so it can be shared.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::dashboard;
use crate::lang::t;

/// Goes up with every change of what both devices share: an older app would drop what it does not know.
pub const FORMAT: u32 = 1;

const VERSION: u32 = 1;
pub const MIN_INTERVAL: u64 = 10;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub version: u32,
    pub settings: Settings,
    pub grafana: Vec<Grafana>,
    pub entries: Vec<Entry>,
}

/// The holder of the code that lets NuskuBoard open pages on a computer.
pub const COMPUTER: &str = "computer";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// `system`, `de` or `en`.
    pub language: String,
    /// Seconds between two checks.
    pub interval: u64,
    /// Failures in a row until an entry is down.
    pub failures: u32,
    pub notifications: bool,
    /// Seconds until the dashboard shows the next group. 0: it stays.
    pub rotate: u64,
    /// Minutes for which something found in a log stays, though newer lines are fine. 0: until it is confirmed.
    pub hold: u64,
    /// Whether to look for new versions by itself.
    pub update_check: UpdateCheck,
    /// Empty: found by itself. The same goes for the next two.
    pub kubectl: String,
    pub kubeconfig: String,
    pub nabuedit: String,
    /// Whether NuskuBoard may open pages on this computer.
    pub remote: bool,
    /// The computer where NuskuBoard opens pages, such as `mac.local`.
    pub computer: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateCheck {
    /// Not answered yet.
    Ask,
    On,
    Off,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "system".into(),
            interval: 60,
            failures: 2,
            notifications: true,
            rotate: 20,
            hold: 60,
            update_check: UpdateCheck::Ask,
            kubectl: String::new(),
            kubeconfig: String::new(),
            nabuedit: String::new(),
            remote: false,
            computer: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grafana {
    pub id: String,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub group: String,
    /// What several checks of a group are about, such as an application. They are shown together.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub system: String,
    /// The name of a symbol. The page knows them and shows that of the check without one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub symbol: String,
    #[serde(default)]
    pub paused: bool,
    /// Seconds. Without it, the general interval applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
    /// Opened with a click on the entry, unless the check has an address of its own.
    #[serde(default)]
    pub link: String,
    /// The address of a Grafana dashboard. NuskuBoard shows its charts for the system.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dashboard: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<Log>,
    pub check: Check,
}

/// What NabuEdit shows for an entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Log {
    File {
        path: String,
    },
    Workload {
        context: String,
        namespace: String,
        /// Such as `deployment/shop`.
        workload: String,
    },
}

impl Log {
    fn validate(&self) -> Result<(), String> {
        let (Self::File { path: text } | Self::Workload { workload: text, .. }) = self;
        let foreign = |c: char| c == '/' || c == '\\';
        // NabuEdit would take it for an option. And Windows would sign in to the server of such a path, whoever that is.
        if text.starts_with('-') || text.chars().take(2).filter(|c| foreign(*c)).count() == 2 {
            return Err(t(
                format!("„{text}“ geht nicht als Log"),
                format!("\"{text}\" is not possible as a log"),
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Check {
    Http(Http),
    Tcp {
        host: String,
        port: u16,
    },
    #[serde(rename_all = "camelCase")]
    Tls {
        host: String,
        port: u16,
        #[serde(default = "warn_days")]
        warn_days: u32,
    },
    Ping {
        host: String,
    },
    Workloads {
        context: String,
        namespace: String,
        /// Such as `deployment/shop`. Empty: all of the namespace.
        #[serde(default)]
        names: Vec<String>,
    },
    Grafana {
        instance: String,
        /// Titles of folders. Empty: all.
        #[serde(default)]
        folders: Vec<String>,
        /// Names of rule groups. Empty: all.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        groups: Vec<String>,
        /// Names of rule groups to leave out, because another entry shows them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        without: Vec<String>,
        /// All of them have to match.
        #[serde(default)]
        labels: BTreeMap<String, String>,
        #[serde(default)]
        firing: Firing,
    },
    Loki(Loki),
}

/// Counts the lines a query finds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Loki {
    /// The Grafana that knows the Loki.
    pub instance: String,
    /// Name or uid of the data source. Empty: the only one.
    #[serde(default)]
    pub source: String,
    /// Such as `{app="shop"} |= "ERROR"`.
    pub query: String,
    /// How far to look back.
    pub minutes: u32,
    /// From how many lines on. Zero: never. The same goes for `down`.
    pub warning: u64,
    pub down: u64,
    /// Added to the query in the link to Grafana only, such as `| logfmt | line_format "{{.msg}}"`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub format: String,
    /// The labels Grafana shows as columns between the time and the line. Empty: no table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
}

fn warn_days() -> u32 {
    21
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Http {
    pub url: String,
    pub head: bool,
    /// Such as `200`, `200-299` or `200,401`. Empty: any success.
    pub status: String,
    pub contains: String,
    /// Such as `components.db.status`.
    pub json_path: String,
    pub json_value: String,
    /// A slower answer is a warning. Zero: never.
    pub slow_ms: u64,
    pub auth: Auth,
    pub user: String,
    /// Turned off on purpose. Then an answer is what is wrong.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Auth {
    #[default]
    None,
    Bearer,
    Basic,
}

/// What a firing alert means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Firing {
    #[default]
    Down,
    Warning,
    /// The label `severity` decides.
    Severity,
}

/// Replaces the file in one step, so that a crash leaves the old or the new one.
pub fn write(path: &Path, content: &impl Serialize) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        // Two may write at the same time.
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let new = path.with_extension(format!("{number}.new"));
        let mut file = fs::File::create(&new)?;
        file.write_all(&serde_json::to_vec_pretty(content)?)?;
        file.sync_all()?;
        fs::rename(new, path)
    };
    write().map_err(|error| error.to_string())
}

impl Config {
    /// Without a file, the configuration is empty.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Self {
                    version: VERSION,
                    ..Self::default()
                })
            }
            Err(error) => return Err(error.to_string()),
        };
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|error| error.to_string())?;
        // First, because a newer file may hold what this version cannot read.
        let version = &value["version"];
        if version.as_u64() != Some(VERSION.into()) {
            return Err(t(
                format!("Die Datei hat Version {version}, dieses NuskuWatch liest nur Version {VERSION}. Ist ein Update nötig?"),
                format!("the file has version {version}, this NuskuWatch only reads version {VERSION}. Does it need an update?"),
            ));
        }
        let config: Self = serde_json::from_value(value).map_err(|error| error.to_string())?;
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        write(path, self)
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for instance in &self.grafana {
            named(&instance.name, &instance.name)?;
            web_address(&instance.url).map_err(|error| format!("{}: {error}", instance.name))?;
            unique(&mut ids, "grafana", &instance.id)?;
        }
        if self.settings.interval < MIN_INTERVAL || self.settings.failures == 0 {
            return Err(t(
                format!("Das Intervall muss mindestens {MIN_INTERVAL} s betragen, die Fehlversuche mindestens 1"),
                format!("The interval must be at least {MIN_INTERVAL} s and the failures at least 1"),
            ));
        }
        if !self.settings.computer.trim().is_empty() {
            host_name(self.settings.computer.trim())?;
        }
        for entry in &self.entries {
            named(&entry.name, &entry.name)?;
            unique(&mut ids, "check", &entry.id)?;
            entry
                .validate(&self.grafana)
                .map_err(|error| format!("{}: {error}", entry.name))?;
        }
        Ok(())
    }

    pub fn instance(&self, id: &str) -> Option<&Grafana> {
        self.grafana.iter().find(|instance| instance.id == id)
    }

    /// Who holds a secret, and the server it is meant for.
    pub fn secret_holders(&self) -> BTreeMap<String, String> {
        let instances = self
            .grafana
            .iter()
            .map(|instance| (format!("grafana:{}", instance.id), origin(&instance.url)));
        let checks = self.entries.iter().filter_map(|entry| match &entry.check {
            Check::Http(http) if http.auth != Auth::None => {
                Some((format!("check:{}", entry.id), origin(&http.url)))
            }
            _ => None,
        });
        let computer = self.settings.computer.trim();
        let computer = (!computer.is_empty()).then(|| (COMPUTER.into(), computer.into()));
        instances.chain(checks).chain(computer).collect()
    }
}

impl Check {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Http(_) => "http",
            Self::Tcp { .. } => "tcp",
            Self::Tls { .. } => "tls",
            Self::Ping { .. } => "ping",
            Self::Workloads { .. } => "workloads",
            Self::Grafana { .. } => "grafana",
            Self::Loki(_) => "loki",
        }
    }

    /// Whether it starts another program. Not every device allows that.
    pub fn needs_program(&self) -> bool {
        matches!(self, Self::Workloads { .. })
            || (matches!(self, Self::Ping { .. }) && !cfg!(target_vendor = "apple"))
    }
}

impl Entry {
    /// For a message. A check of a system is called like many others, such as "Log".
    pub fn title(&self) -> String {
        if self.system.is_empty() {
            return self.name.clone();
        }
        let path = [&self.group, &self.system, &self.name];
        let path: Vec<&str> = path
            .into_iter()
            .map(String::as_str)
            .filter(|it| !it.is_empty())
            .collect();
        path.join(" › ")
    }

    pub fn validate(&self, instances: &[Grafana]) -> Result<(), String> {
        if self.interval.is_some_and(|it| it < MIN_INTERVAL) {
            return Err(t(
                format!("Das Intervall muss mindestens {MIN_INTERVAL} s betragen"),
                format!("The interval must be at least {MIN_INTERVAL} s"),
            ));
        }
        if !self.link.is_empty() {
            web_address(&self.link)?;
        }
        if !self.dashboard.is_empty() {
            dashboard::address(&self.dashboard, instances)?;
        }
        if let Some(log) = &self.log {
            log.validate()?;
        }
        match &self.check {
            Check::Http(http) => {
                web_address(&http.url)?;
                if !http.status.trim().is_empty() {
                    status_ranges(&http.status)?;
                }
                Ok(())
            }
            Check::Tcp { host, port } | Check::Tls { host, port, .. } => {
                if *port == 0 {
                    return Err(t("Der Port fehlt", "The port is missing").into());
                }
                host_name(host)
            }
            Check::Ping { host } => host_name(host),
            Check::Workloads {
                context, namespace, ..
            } => {
                if context.is_empty() || namespace.is_empty() {
                    return Err(t(
                        "Kontext und Namespace fehlen",
                        "Context and namespace are missing",
                    )
                    .into());
                }
                Ok(())
            }
            Check::Grafana { instance, .. } => known(instance, instances),
            Check::Loki(loki) => {
                known(&loki.instance, instances)?;
                if !loki.query.trim_start().starts_with('{') {
                    return Err(t(
                        "Die Abfrage muss mit {…} beginnen, z. B. {app=\"shop\"} |= \"ERROR\"",
                        "The query must begin with {…}, such as {app=\"shop\"} |= \"ERROR\"",
                    )
                    .into());
                }
                let format = loki.format.trim();
                if !format.is_empty() && !format.starts_with('|') {
                    return Err(t(
                        "Das Format muss mit | beginnen, z. B. | logfmt | line_format \"{{.msg}}\"",
                        "The format must begin with |, such as | logfmt | line_format \"{{.msg}}\"",
                    )
                    .into());
                }
                if !(1..=1440).contains(&loki.minutes) {
                    return Err(t(
                        "Der Zeitraum muss 1 bis 1440 Minuten betragen",
                        "The time must be 1 to 1440 minutes",
                    )
                    .into());
                }
                if loki.warning == 0 && loki.down == 0 {
                    return Err(t(
                        "Eine Schwelle für Warnung oder Störung fehlt",
                        "A limit for a warning or a failure is missing",
                    )
                    .into());
                }
                Ok(())
            }
        }
    }
}

fn known(instance: &str, instances: &[Grafana]) -> Result<(), String> {
    if instances.iter().any(|it| it.id == instance) {
        return Ok(());
    }
    Err(t(
        "Die Grafana-Instanz fehlt",
        "The Grafana instance is missing",
    )
    .into())
}

fn named(name: &str, what: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err(t(
            format!("Ein Name fehlt {what}"),
            format!("A name is missing {what}"),
        )
        .trim()
        .into());
    }
    Ok(())
}

fn unique(ids: &mut HashSet<String>, kind: &str, id: &str) -> Result<(), String> {
    // It is part of the name of a secret. With a space it could look like that of another one.
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    let holder = format!("{kind}:{id}");
    if id.is_empty() || !id.chars().all(plain) || !ids.insert(holder.clone()) {
        return Err(t(
            format!("Die Kennung {holder} fehlt, ist doppelt oder enthält andere Zeichen als Buchstaben, Ziffern, - und _"),
            format!("The id {holder} is missing, used twice or has other characters than letters, digits, - and _"),
        ));
    }
    Ok(())
}

/// Only for the web, and without a password that would end up in the file.
pub fn web_address(address: &str) -> Result<Url, String> {
    let invalid = || {
        t(
            format!("„{address}“ ist keine Adresse mit http:// oder https://"),
            format!("\"{address}\" is not an address with http:// or https://"),
        )
    };
    let url = Url::parse(address).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid());
    }
    if url.password().is_some() {
        return Err(t(
            "Zugangsdaten gehören nicht in die Adresse",
            "Credentials do not belong into the address",
        )
        .into());
    }
    Ok(url)
}

/// The server an address belongs to, as it is used to keep secrets.
pub fn origin(address: &str) -> String {
    Url::parse(address).map_or(String::new(), |url| url.origin().ascii_serialization())
}

/// The name also becomes an argument of `ping`, so it must not look like an option.
fn host_name(host: &str) -> Result<(), String> {
    let valid = |c: char| c.is_alphanumeric() || "-._:%".contains(c);
    if host.is_empty() || host.starts_with('-') || !host.chars().all(valid) {
        return Err(t(
            format!("„{host}“ ist kein Name eines Rechners"),
            format!("\"{host}\" is not the name of a host"),
        ));
    }
    Ok(())
}

pub fn status_ranges(text: &str) -> Result<Vec<(u16, u16)>, String> {
    let code = |text: &str| {
        text.trim()
            .parse::<u16>()
            .ok()
            .filter(|code| (100..600).contains(code))
    };
    text.split(',')
        .map(|part| {
            let (from, to) = part.split_once('-').unwrap_or((part, part));
            code(from).zip(code(to)).filter(|(from, to)| from <= to)
        })
        .collect::<Option<_>>()
        .ok_or_else(|| {
            t(
                format!("„{text}“ ist kein Status wie 200, 200-299 oder 200,401"),
                format!("\"{text}\" is not a status such as 200, 200-299 or 200,401"),
            )
        })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn entry(id: &str, check: serde_json::Value) -> Entry {
        serde_json::from_value(json!({ "id": id, "name": id, "check": check })).unwrap()
    }

    fn config(entries: Vec<Entry>) -> Config {
        Config {
            version: VERSION,
            entries,
            ..Config::default()
        }
    }

    #[test]
    fn a_message_names_the_system_of_a_check() {
        let mut log = entry("Log", json!({ "type": "ping", "host": "a" }));
        log.group = "Prod".into();
        assert_eq!(log.title(), "Log");
        log.system = "TPM".into();
        assert_eq!(log.title(), "Prod › TPM › Log");
        log.group.clear();
        assert_eq!(log.title(), "TPM › Log");
    }

    #[test]
    fn survives_the_file_and_never_replaces_a_broken_one() {
        let folder = std::env::temp_dir().join(format!("nuskuwatch-config-{}", std::process::id()));
        let path = folder.join("config.json");
        assert_eq!(Config::load(&path).unwrap(), config(vec![]));
        let stored = config(vec![
            Entry {
                symbol: "key".into(),
                system: "Keycloak".into(),
                ..entry("a", json!({ "type": "http", "url": "https://a/health" }))
            },
            entry("b", json!({ "type": "tls", "host": "b", "port": 443 })),
            entry(
                "c",
                json!({ "type": "workloads", "context": "x", "namespace": "y" }),
            ),
        ]);
        stored.save(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), stored);
        fs::write(&path, "{").unwrap();
        assert!(Config::load(&path).is_err());
        fs::write(
            &path,
            r#"{"version":99,"entries":[{"check":{"type":"future"}}]}"#,
        )
        .unwrap();
        assert!(Config::load(&path).unwrap_err().contains("99"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn refuses_what_cannot_be_checked() {
        for check in [
            json!({ "type": "http", "url": "file:///etc/passwd" }),
            json!({ "type": "http", "url": "https://a:b@c/" }),
            json!({ "type": "http", "url": "https://a", "status": "2xx" }),
            json!({ "type": "tcp", "host": "a", "port": 0 }),
            json!({ "type": "ping", "host": "-f" }),
            json!({ "type": "ping", "host": "a b" }),
            json!({ "type": "workloads", "context": "", "namespace": "a" }),
            json!({ "type": "grafana", "instance": "gone" }),
            json!({ "type": "loki", "instance": "gone", "query": "{a=\"b\"}", "minutes": 5, "warning": 1, "down": 0 }),
        ] {
            let text = check.to_string();
            assert!(
                config(vec![entry("a", check)]).validate().is_err(),
                "{text}"
            );
        }
        let check = json!({ "type": "ping", "host": "a" });
        let twice = config(vec![entry("a", check.clone()), entry("a", check)]);
        assert!(twice.validate().is_err());
    }

    #[test]
    fn refuses_what_could_reach_more_than_it_says() {
        let check = json!({ "type": "ping", "host": "a" });
        // Like the name under which the secret of "g" is stored.
        for id in ["", "g https://g.example.com", "a:b"] {
            let named = config(vec![entry(id, check.clone())]);
            assert!(named.validate().is_err(), "{id}");
        }
        for path in ["\\\\evil\\share\\a.log", "//evil/a", "/\\evil/a", "--goto"] {
            let mut entry = entry("a", check.clone());
            entry.log = Some(Log::File { path: path.into() });
            assert!(config(vec![entry]).validate().is_err(), "{path}");
        }
    }

    #[test]
    fn a_log_check_needs_a_query_a_time_and_a_limit() {
        let instances = [Grafana {
            id: "g".into(),
            name: "g".into(),
            url: "https://g".into(),
        }];
        let valid = |query: &str, minutes: u32, warning: u64| {
            let check = json!({ "type": "loki", "instance": "g", "query": query, "minutes": minutes, "warning": warning, "down": 0 });
            entry("a", check).validate(&instances).is_ok()
        };
        assert!(valid(r#"{a="b"} |= "x""#, 5, 1));
        assert!(!valid("ERROR", 5, 1));
        assert!(!valid(r#"{a="b"}"#, 0, 1));
        assert!(!valid(r#"{a="b"}"#, 5, 0));
        let formatted = |format: &str| {
            let check = json!({ "type": "loki", "instance": "g", "query": "{a=\"b\"}", "minutes": 5, "warning": 1, "down": 0, "format": format });
            entry("a", check).validate(&instances).is_ok()
        };
        assert!(formatted("") && formatted(" | logfmt"));
        assert!(!formatted("logfmt"));
    }

    #[test]
    fn reads_status_ranges() {
        assert_eq!(
            status_ranges("200-299, 401").unwrap(),
            [(200, 299), (401, 401)]
        );
        for wrong in ["", "299-200", "20", "a"] {
            assert!(status_ranges(wrong).is_err(), "{wrong}");
        }
    }
}
