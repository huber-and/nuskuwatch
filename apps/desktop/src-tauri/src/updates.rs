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

//! Looks for new versions on GitHub and installs one, but only when the user says so. It lives in the backend, because
//! the app runs for weeks without a window.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::Monitoring;
use nuskuwatch_core::config::UpdateCheck;
use nuskuwatch_core::lang::t;
use nuskuwatch_core::monitor::now;

const DAY: i64 = 24 * 60 * 60 * 1000;
/// After a failed look, such as without a network.
const RETRY: i64 = 60 * 60 * 1000;
/// Without any data for so long, a connection is given up.
const SILENCE: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Checking,
    Downloading,
    Installing,
}

#[derive(Default)]
pub struct Updates(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    found: Option<Update>,
    step: Option<Step>,
    percent: Option<u8>,
    /// When to look next by itself. At the start that is at once.
    due: i64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// A build without a public key cannot verify updates, so it does not look for any.
    supported: bool,
    /// The user has not said yet whether the app may look by itself.
    ask: bool,
    current: String,
    /// The new version, if there is one.
    version: Option<String>,
    step: Option<Step>,
    percent: Option<u8>,
}

fn supported(app: &AppHandle) -> bool {
    has_key(app.config().plugins.0.get("updater"))
}

fn has_key(updater: Option<&serde_json::Value>) -> bool {
    let key = updater.and_then(|it| it["pubkey"].as_str());
    key.is_some_and(|key| !key.is_empty())
}

pub fn view(app: &AppHandle) -> View {
    let supported = supported(app);
    let monitor = app.state::<Monitoring>();
    let unanswered = monitor.config().settings.update_check == UpdateCheck::Ask;
    let updates = app.state::<Updates>();
    let inner = updates.0.lock().unwrap();
    View {
        supported,
        // With a damaged file the answer could not be stored.
        ask: supported && unanswered && monitor.problem().is_none(),
        current: app.package_info().version.to_string(),
        version: inner.found.as_ref().map(|it| it.version.clone()),
        step: inner.step,
        percent: inner.percent,
    }
}

pub fn publish(app: &AppHandle) {
    let _ = app.emit("updates", view(app));
}

/// Changes what is known and tells the windows.
fn change<T>(app: &AppHandle, action: impl FnOnce(&mut Inner) -> T) -> T {
    let result = action(&mut app.state::<Updates>().0.lock().unwrap());
    publish(app);
    result
}

/// Looks at the start and then once a day, if the user agreed.
pub async fn run(app: AppHandle) {
    if !supported(&app) {
        return;
    }
    loop {
        let on = app.state::<Monitoring>().config().settings.update_check == UpdateCheck::On;
        // The clock goes on while the computer sleeps, a timer does not.
        let due = app.state::<Updates>().0.lock().unwrap().due;
        // A clock that was set back must not stop this.
        if on && !(1..=DAY).contains(&(due - now())) {
            let known = view(&app).version;
            match check(&app).await {
                Ok(()) => announce(&app, known),
                Err(error) => nuskuwatch_core::log::note(&format!("updates: {error}")),
            }
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
}

/// Once for each version. Nobody may be looking at a window.
fn announce(app: &AppHandle, known: Option<String>) {
    let monitor = app.state::<Monitoring>();
    let quiet = !monitor.config().settings.notifications || monitor.status().muted_until.is_some();
    let Some(version) = view(app).version.filter(|it| Some(it) != known.as_ref()) else {
        return;
    };
    if quiet {
        return;
    }
    let title = t(
        format!("NuskuWatch {version} ist verfügbar"),
        format!("NuskuWatch {version} is available"),
    );
    let text = t(
        "Ein Klick auf das Symbol bietet die Installation an.",
        "Click the icon to install it.",
    );
    let message = app.notification().builder().title(title).body(text);
    if let Err(error) = message.show() {
        nuskuwatch_core::log::note(&error.to_string());
    }
}

/// Does nothing while another step runs.
pub async fn check(app: &AppHandle) -> Result<(), String> {
    if !begin(app, Step::Checking) {
        return Ok(());
    }
    let result = look(app).await;
    change(app, |inner| {
        inner.step = None;
        inner.due = now() + if result.is_ok() { DAY } else { RETRY };
        result.map(|found| inner.found = found)
    })
    .map_err(|error| {
        t(
            format!("Die Suche nach Updates ist fehlgeschlagen: {error}"),
            format!("Checking for updates failed: {error}"),
        )
    })
}

async fn look(app: &AppHandle) -> Result<Option<Update>, Error> {
    let updater = app
        .updater_builder()
        .configure_client(|client| client.connect_timeout(SILENCE).read_timeout(SILENCE))
        .build()?;
    updater.check().await
}

/// Downloads, verifies and installs what was found, then starts the new version.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let found = app.state::<Updates>().0.lock().unwrap().found.clone();
    let Some(update) = found else {
        return Ok(());
    };
    if !begin(app, Step::Downloading) {
        return Ok(());
    }
    let result = download_and_install(app, update).await;
    if result.is_ok() {
        // On Windows the app has ended by now, and the installer starts the new version.
        app.request_restart();
        return Ok(());
    }
    change(app, |inner| (inner.step, inner.percent) = (None, None));
    result.map_err(|error| {
        t(
            format!("Das Update ist fehlgeschlagen: {error}"),
            format!("The update failed: {error}"),
        )
    })
}

async fn download_and_install(app: &AppHandle, update: Update) -> Result<(), String> {
    let mut received = 0;
    let on_chunk = |length: usize, total: Option<u64>| {
        received += length as u64;
        let percent = percent(received, total);
        let known = app.state::<Updates>().0.lock().unwrap().percent;
        if percent != known {
            change(app, |inner| inner.percent = percent);
        }
    };
    let package = update.download(on_chunk, || ()).await;
    let package = package.map_err(|error| error.to_string())?;
    change(app, |inner| inner.step = Some(Step::Installing));
    tauri::async_runtime::spawn_blocking(move || update.install(package))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn begin(app: &AppHandle, step: Step) -> bool {
    change(app, |inner| {
        let free = inner.step.is_none();
        if free {
            (inner.step, inner.percent) = (Some(step), None);
        }
        free
    })
}

fn percent(received: u64, total: Option<u64>) -> Option<u8> {
    let total = total.filter(|it| *it > 0)?;
    Some((received * 100 / total).min(100) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn progress_needs_a_known_size() {
        assert_eq!(percent(50, Some(200)), Some(25));
        assert_eq!(percent(300, Some(200)), Some(100));
        assert_eq!(percent(50, None), None);
        assert_eq!(percent(50, Some(0)), None);
    }

    #[test]
    fn without_a_key_there_are_no_updates() {
        assert!(has_key(Some(&json!({ "pubkey": "abc" }))));
        assert!(!has_key(Some(&json!({ "pubkey": "" }))));
        assert!(!has_key(Some(&json!({}))));
        assert!(!has_key(None));
    }
}
