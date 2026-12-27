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

use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::lang::t;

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
    /// Empty: found by itself. The same goes for the next two.
    pub kubectl: String,
    pub kubeconfig: String,
    pub nabuedit: String,
    pub mini: bool,
    pub mini_on_top: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "system".into(),
            interval: 60,
            failures: 2,
            notifications: true,
            kubectl: String::new(),
            kubeconfig: String::new(),
            nabuedit: String::new(),
            mini: false,
            mini_on_top: true,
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
    #[serde(default)]
    pub paused: bool,
    /// Seconds. Without it, the general interval applies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
    /// Opened with a click on the entry, unless the check has an address of its own.
    #[serde(default)]
    pub link: String,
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
        /// All of them have to match.
        #[serde(default)]
        labels: BTreeMap<String, String>,
        #[serde(default)]
        firing: Firing,
    },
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
        let config: Self = serde_json::from_str(&text).map_err(|error| error.to_string())?;
        if config.version != VERSION {
            return Err(t(
                format!("Version {} wird nicht unterstützt", config.version),
                format!("version {} is not supported", config.version),
            ));
        }
        config.validate()?;
        Ok(config)
    }

    /// Replaces the file in one step, so that a crash leaves the old or the new one.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)?;
            }
            let new = path.with_extension("json.new");
            let mut file = fs::File::create(&new)?;
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            fs::rename(new, path)
        };
        write().map_err(|error| error.to_string())
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut ids = HashSet::new();
        for instance in &self.grafana {
            named(&instance.name, &instance.name)?;
            web_address(&instance.url).map_err(|error| format!("{}: {error}", instance.name))?;
            unique(&mut ids, format!("grafana:{}", instance.id))?;
        }
        if self.settings.interval < MIN_INTERVAL || self.settings.failures == 0 {
            return Err(t(
                format!("Das Intervall muss mindestens {MIN_INTERVAL} s betragen, die Fehlversuche mindestens 1"),
                format!("The interval must be at least {MIN_INTERVAL} s and the failures at least 1"),
            ));
        }
        for entry in &self.entries {
            named(&entry.name, &entry.name)?;
            unique(&mut ids, format!("check:{}", entry.id))?;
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
        instances.chain(checks).collect()
    }
}

impl Entry {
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
            Check::Grafana { instance, .. } => {
                if instances.iter().any(|it| it.id == *instance) {
                    return Ok(());
                }
                Err(t(
                    "Die Grafana-Instanz fehlt",
                    "The Grafana instance is missing",
                )
                .into())
            }
        }
    }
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

fn unique(ids: &mut HashSet<String>, id: String) -> Result<(), String> {
    if id.ends_with(':') || !ids.insert(id.clone()) {
        return Err(t(
            format!("Die Kennung {id} fehlt oder ist doppelt"),
            format!("The id {id} is missing or used twice"),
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

fn origin(address: &str) -> String {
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
    fn survives_the_file_and_never_replaces_a_broken_one() {
        let folder = std::env::temp_dir().join(format!("nuskuwatch-config-{}", std::process::id()));
        let path = folder.join("config.json");
        assert_eq!(Config::load(&path).unwrap(), config(vec![]));
        let stored = config(vec![
            entry("a", json!({ "type": "http", "url": "https://a/health" })),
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
        fs::write(&path, r#"{"version":99}"#).unwrap();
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
