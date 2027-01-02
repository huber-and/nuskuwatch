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

//! What the pages of both apps ask for: loading, trying out and storing the configuration.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use crate::config::{Config, Entry};
use crate::lang::{self, t};
use crate::log;
use crate::monitor::{blocking, Monitor};
use crate::secrets::{self, Secrets};
use crate::state::Outcome;

/// How many configurations are kept that were replaced by the other device, and for how many days.
const KEPT: usize = 10;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    pub config: Config,
    pub path: PathBuf,
    pub problem: Option<String>,
    /// Those that have one. The secrets themselves stay here.
    pub secrets: Vec<String>,
    pub version: String,
    /// The file that says what went wrong.
    pub log: PathBuf,
    /// When the configuration came from the other device, since the start.
    pub adopted: Option<i64>,
}

pub fn choose_language(setting: &str) {
    lang::choose(setting, &sys_locale::get_locale().unwrap_or_default());
}

/// May block while the system asks the user.
pub fn view(monitor: &Monitor, path: &Path) -> ConfigView {
    let config = monitor.config();
    let holders = config.secret_holders().into_iter();
    ConfigView {
        secrets: holders
            .filter(|(holder, server)| matches!(monitor.secrets.get(holder, server), Ok(Some(_))))
            .map(|(holder, _)| holder)
            .collect(),
        config,
        path: path.to_path_buf(),
        problem: monitor.problem(),
        version: log::version(),
        log: log::path(),
        adopted: monitor.adopted(),
    }
}

/// Writes the configuration, but does not put it to use yet.
pub fn write(monitor: &Monitor, path: &Path, config: &Config) -> Result<(), String> {
    if let Some(problem) = monitor.problem() {
        return Err(t(
            format!("Die Datei ist ungültig und wird nicht überschrieben: {problem}"),
            format!("The file is invalid and will not be overwritten: {problem}"),
        ));
    }
    config.validate()?;
    config.save(path)
}

/// Writes the configuration with the secrets that were entered, then lets `apply` put it to use.
pub fn save(
    monitor: &Monitor,
    path: &Path,
    config: Config,
    secrets: &HashMap<String, String>,
    apply: impl FnOnce(Config),
) -> Result<(), String> {
    config.validate()?;
    let old = monitor.config().secret_holders();
    let new = config.secret_holders();
    if monitor.problem().is_none() {
        for (holder, server) in &new {
            if let Some(secret) = secrets.get(holder) {
                monitor.secrets.set(holder, server, Some(secret))?;
            }
        }
    }
    write(monitor, path, &config)?;
    apply(config);
    for (holder, server) in secrets::unused(old, &new) {
        // It stays bound to its server, so a leftover does no harm.
        if let Err(error) = monitor.secrets.set(&holder, &server, None) {
            log::note(&error);
        }
    }
    Ok(())
}

/// Takes over what was changed on the other device. Secrets that are no longer needed stay: they are bound to their
/// server, and the change may be taken back.
pub fn adopt(
    monitor: &Monitor,
    path: &Path,
    config: Config,
    apply: impl FnOnce(Config),
) -> Result<(), String> {
    config.validate()?;
    set_aside(path).map_err(|error| error.to_string())?;
    write(monitor, path, &config)?;
    monitor.note_adopted();
    log::note("took over the configuration of the other device");
    apply(config);
    Ok(())
}

/// Keeps the configuration before it is replaced by that of the other device.
fn set_aside(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let folder = path.with_file_name("before-sync");
    std::fs::create_dir_all(&folder)?;
    let copy = folder.join(format!("config-{}.json", log::stamp()));
    // Of several within a second, the first one is the old one.
    if !copy.exists() {
        std::fs::copy(path, copy)?;
    }
    let files = std::fs::read_dir(&folder)?.flatten().map(|it| it.path());
    superfluous(files.collect())
        .iter()
        .try_for_each(std::fs::remove_file)
}

/// Stay: the last ones, and the first one of each of the last days. So many changes at once push out nothing older.
fn superfluous(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    // The names tell the time.
    files.sort();
    let day = |file: &PathBuf| {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        name.chars()
            .take("config-2027-01-01".len())
            .collect::<String>()
    };
    let mut firsts = files.clone();
    firsts.dedup_by_key(|it| day(it));
    let firsts = firsts.split_off(firsts.len().saturating_sub(KEPT));
    files.truncate(files.len().saturating_sub(KEPT));
    files.retain(|it| !firsts.contains(it));
    files
}

/// Takes over the configuration of another device, also instead of one that cannot be read. It brings no secrets.
pub fn import(
    monitor: &Monitor,
    path: &Path,
    text: &str,
    apply: impl FnOnce(Config),
) -> Result<(), String> {
    let mut config = Config::parse(text)?;
    // They belong to this device. The other one is most likely that computer.
    let own = monitor.config().settings;
    (config.settings.computer, config.settings.remote) = (own.computer, own.remote);
    if monitor.problem().is_some() {
        config.save(path)?;
        apply(config);
        return Ok(());
    }
    save(monitor, path, config, &HashMap::new(), apply)
}

/// Tries an entry before it is stored. A stored secret is only used for the server it belongs to.
pub async fn try_entry(
    monitor: Arc<Monitor>,
    entry: Entry,
    config: Config,
    secret: Option<String>,
) -> Result<Outcome, String> {
    entry.validate(&config.grafana)?;
    let trial = Config {
        entries: vec![entry.clone()],
        ..config
    };
    let secrets = Secrets::new(true);
    for (holder, server) in trial.secret_holders() {
        let own = holder == format!("check:{}", entry.id);
        let secret = match &secret {
            Some(secret) if own => Some(secret.clone()),
            _ => {
                let (monitor, holder, server) = (monitor.clone(), holder.clone(), server.clone());
                blocking(move || monitor.secrets.get(&holder, &server)).await?
            }
        };
        secrets.set(&holder, &server, secret.as_deref())?;
    }
    let trial_monitor = Monitor::new(Ok(Config::default()), secrets);
    let trial_monitor = if monitor.runs_programs() {
        trial_monitor
    } else {
        trial_monitor.without_programs()
    };
    Ok(trial_monitor.try_out(entry, trial).await)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const FILE: &str = r#"{ "version": 1, "grafana": [{ "id": "g", "name": "G", "url": "https://g.example.com" }],
        "entries": [{ "id": "a", "name": "A", "check": { "type": "tcp", "host": "a.example.com", "port": 1 } }] }"#;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("nuskuwatch-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_wrong_file_leaves_everything_as_it_is() {
        let folder = folder("wrong");
        let path = folder.join("config.json");
        let monitor = Monitor::new(Ok(Config::default()), Secrets::new(true));
        for text in ["no json", r#"{ "version": 2 }"#] {
            assert!(import(&monitor, &path, text, |_| panic!("applied")).is_err());
        }
        assert!(!path.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_replaces_the_configuration_and_a_broken_one() {
        let folder = folder("import");
        let path = folder.join("config.json");
        for config in [Ok(Config::default()), Err("broken".to_string())] {
            std::fs::write(&path, "{").unwrap();
            let monitor = Monitor::new(config, Secrets::new(true));
            import(&monitor, &path, FILE, |config| monitor.replace(config)).unwrap();
            assert_eq!(monitor.config().entries.len(), 1);
            assert_eq!(monitor.problem(), None);
            assert_eq!(Config::load(&path).unwrap(), monitor.config());
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[tokio::test]
    async fn the_code_of_the_computer_is_found_again() {
        let folder = folder("computer");
        let path = folder.join("config.json");
        let monitor = Monitor::new(Ok(Config::default()), Secrets::new(true));
        let mut config = Config::default();
        // Nobody has this name, so it gets as far as the network.
        config.settings.computer = "computer.invalid".into();
        let request = crate::remote::Request::Link { id: "a".into() };
        save(&monitor, &path, config.clone(), &HashMap::new(), |it| {
            monitor.replace(it)
        })
        .unwrap();
        let missing = crate::sync::open(&monitor, request.clone())
            .await
            .unwrap_err();
        assert!(!missing.contains("computer.invalid"));
        let code = HashMap::from([(crate::config::COMPUTER.into(), crate::remote::new_code())]);
        save(&monitor, &path, config, &code, |it| monitor.replace(it)).unwrap();
        let error = crate::sync::open(&monitor, request.clone())
            .await
            .unwrap_err();
        assert!(error.contains("computer.invalid"), "{error}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_pages_know_every_field() {
        let log = json!({ "type": "file", "path": "/a" });
        let workload =
            json!({ "type": "workload", "context": "a", "namespace": "b", "workload": "c" });
        let checks = [
            json!({ "type": "http", "url": "https://a", "off": true }),
            json!({ "type": "tcp", "host": "a", "port": 1 }),
            json!({ "type": "tls", "host": "a", "port": 1 }),
            json!({ "type": "ping", "host": "a" }),
            json!({ "type": "workloads", "context": "a", "namespace": "b", "names": ["c"] }),
            json!({ "type": "grafana", "instance": "g", "folders": ["a"], "groups": ["b"], "without": ["c"], "labels": { "d": "e" } }),
            json!({ "type": "loki", "instance": "g", "query": "{}", "minutes": 5, "warning": 1, "down": 2, "format": "f", "fields": ["a"] }),
        ];
        let full = |(index, check): (usize, &serde_json::Value)| {
            let log = if index == 0 { &log } else { &workload };
            json!({ "id": index.to_string(), "name": "a", "group": "b", "system": "c", "symbol": "d", "paused": true,
                "interval": 60, "link": "e", "dashboard": "f", "log": log, "check": check })
        };
        let plain = json!({ "id": "x", "name": "a", "check": checks[1] });
        let entries: Vec<_> = checks.iter().enumerate().map(full).chain([plain]).collect();
        let grafana = json!([{ "id": "g", "name": "a", "url": "https://g" }]);
        let config = json!({ "version": 1, "grafana": grafana, "entries": entries });
        let view = |full: bool| ConfigView {
            config: serde_json::from_value(config.clone()).unwrap(),
            path: "a".into(),
            problem: full.then(|| "b".into()),
            secrets: vec!["c".into()],
            version: "d".into(),
            log: "e".into(),
            adopted: full.then_some(1),
        };
        crate::tests::sample("ConfigView", &[view(true), view(false)]);
    }

    #[test]
    fn what_comes_from_the_other_device_keeps_the_old_file_and_the_tokens() {
        let folder = folder("adopt");
        let path = folder.join("config.json");
        let monitor = Monitor::new(Ok(Config::parse(FILE).unwrap()), Secrets::new(true));
        let server = "https://g.example.com";
        monitor.secrets.set("grafana:g", server, Some("x")).unwrap();
        monitor.config().save(&path).unwrap();
        let mut config = monitor.config();
        config.grafana[0].url = "https://wrong.example.com".into();
        adopt(&monitor, &path, config, |it| monitor.replace(it)).unwrap();
        assert!(monitor.adopted().is_some());
        let token = monitor.secrets.get("grafana:g", server);
        assert_eq!(token.unwrap().as_deref(), Some("x"));
        let kept = std::fs::read_dir(folder.join("before-sync")).unwrap();
        let kept: Vec<_> = kept.map(|it| it.unwrap().path()).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(Config::load(&kept[0]).unwrap().grafana[0].url, server);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn many_changes_at_once_do_not_push_out_the_old_configurations() {
        let file = |day: u32, second: u32| {
            PathBuf::from(format!("config-2027-01-{day:02}T10-00-{second:02}Z.json"))
        };
        let quiet = (1..=12).map(|day| file(day, 0));
        let files: Vec<_> = quiet
            .chain((1..=50).map(|second| file(12, second)))
            .collect();
        let gone = superfluous(files.clone());
        let left: Vec<_> = files.iter().filter(|it| !gone.contains(it)).collect();
        assert_eq!(left.len(), 2 * KEPT);
        assert_eq!((left[0], left[9]), (&file(3, 0), &file(12, 0)));
    }

    #[test]
    fn an_instance_that_stays_keeps_its_token() {
        let folder = folder("token");
        let path = folder.join("config.json");
        let monitor = Monitor::new(Ok(Config::parse(FILE).unwrap()), Secrets::new(true));
        let set = |server| monitor.secrets.set("grafana:g", server, Some("x"));
        set("https://g.example.com").unwrap();
        let mut own = monitor.config();
        own.settings.computer = "mac.local".into();
        monitor.replace(own);
        let computer = crate::config::COMPUTER;
        monitor
            .secrets
            .set(computer, "mac.local", Some("x"))
            .unwrap();
        import(&monitor, &path, FILE, |config| monitor.replace(config)).unwrap();
        assert_eq!(view(&monitor, &path).secrets, [computer, "grafana:g"]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
