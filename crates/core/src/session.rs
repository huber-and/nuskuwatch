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
use crate::monitor::{blocking, Monitor};
use crate::secrets::{self, Secrets};
use crate::state::Outcome;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    pub config: Config,
    pub path: PathBuf,
    pub problem: Option<String>,
    /// Those that have one. The secrets themselves stay here.
    pub secrets: Vec<String>,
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
            eprintln!("nuskuwatch: {error}");
        }
    }
    Ok(())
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
        let missing = monitor.open_elsewhere(request.clone()).await.unwrap_err();
        assert!(!missing.contains("computer.invalid"));
        let code = HashMap::from([(crate::config::COMPUTER.into(), crate::remote::new_code())]);
        save(&monitor, &path, config, &code, |it| monitor.replace(it)).unwrap();
        let error = monitor.open_elsewhere(request.clone()).await.unwrap_err();
        assert!(error.contains("computer.invalid"), "{error}");
        std::fs::remove_dir_all(folder).unwrap();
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
