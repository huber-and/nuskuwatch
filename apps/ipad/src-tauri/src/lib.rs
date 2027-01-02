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

//! NuskuBoard, the dashboard for the iPad. It does the checks itself while it is in front.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use nuskuwatch_core::config::{Config, Entry};
use nuskuwatch_core::dashboard::Dashboard;
use nuskuwatch_core::lang;
use nuskuwatch_core::log;
use nuskuwatch_core::monitor::{Monitor, Status};
use nuskuwatch_core::remote::Request;
use nuskuwatch_core::secrets::Secrets;
use nuskuwatch_core::session::{self, choose_language, ConfigView};
use nuskuwatch_core::state::Outcome;
use nuskuwatch_core::sync;
use tauri::{AppHandle, Emitter, Manager};

type Monitoring = Arc<Monitor>;

struct Paths {
    config: PathBuf,
}

/// The last status that was sent, because most checks change nothing worth drawing.
#[derive(Default)]
struct Published(Mutex<Option<Status>>);

fn publish(app: &AppHandle) {
    let published = app.state::<Published>();
    // Held while sending, so that an older status never follows a newer one.
    let mut last = published.0.lock().unwrap();
    let status = app.state::<Monitoring>().status();
    if last.as_ref() != Some(&status) {
        let _ = app.emit("status", &status);
        *last = Some(status);
    }
}

fn apply(app: &AppHandle, config: Config) {
    choose_language(&config.settings.language);
    app.state::<Monitoring>().replace(config);
    publish(app);
    let _ = app.emit("config", ());
}

#[tauri::command]
fn language() -> &'static str {
    lang::code()
}

#[tauri::command]
fn status(monitor: tauri::State<Monitoring>) -> Status {
    monitor.status()
}

#[tauri::command]
fn check_now(monitor: tauri::State<Monitoring>, id: Option<String>) {
    monitor.check_now(id.as_deref());
}

#[tauri::command]
fn confirm(app: AppHandle, monitor: tauri::State<Monitoring>, id: String) {
    monitor.confirm(&id);
    publish(&app);
}

#[tauri::command(async)]
fn load_config(app: AppHandle, monitor: tauri::State<Monitoring>) -> ConfigView {
    session::view(&monitor, &app.state::<Paths>().config)
}

#[tauri::command(async)]
fn reload_config(app: AppHandle) -> Result<(), String> {
    let config = Config::load(&app.state::<Paths>().config)?;
    apply(&app, config);
    Ok(())
}

/// `secrets` holds only those that were entered.
#[tauri::command(async)]
fn save_config(
    app: AppHandle,
    monitor: tauri::State<Monitoring>,
    config: Config,
    secrets: HashMap<String, String>,
) -> Result<(), String> {
    let path = &app.state::<Paths>().config;
    session::save(&monitor, path, config, &secrets, |config| {
        apply(&app, config);
    })
}

/// Takes over the `config.json` of NuskuWatch.
#[tauri::command(async)]
fn import_config(
    app: AppHandle,
    monitor: tauri::State<Monitoring>,
    text: String,
) -> Result<(), String> {
    let path = &app.state::<Paths>().config;
    session::import(&monitor, path, &text, |config| apply(&app, config))
}

#[tauri::command]
async fn try_entry(
    monitor: tauri::State<'_, Monitoring>,
    entry: Entry,
    config: Config,
    secret: Option<String>,
) -> Result<Outcome, String> {
    session::try_entry(monitor.inner().clone(), entry, config, secret).await
}

/// The charts behind an entry.
#[tauri::command]
async fn dashboard(
    monitor: tauri::State<'_, Monitoring>,
    id: String,
    span: i64,
) -> Result<Dashboard, String> {
    monitor.dashboard(&id, span).await
}

/// Opens a page on the computer of the settings.
#[tauri::command]
async fn open_on_computer(
    monitor: tauri::State<'_, Monitoring>,
    request: Request,
) -> Result<(), String> {
    sync::open(&monitor, request).await
}

/// Keeps the screen on, so that the dashboard can be read from afar.
#[tauri::command]
fn keep_awake(app: AppHandle, on: bool) -> Result<(), String> {
    app.run_on_main_thread(move || set_awake(on))
        .map_err(|error| error.to_string())
}

#[cfg(target_os = "ios")]
fn set_awake(on: bool) {
    if let Some(main) = objc2::MainThreadMarker::new() {
        objc2_ui_kit::UIApplication::sharedApplication(main).setIdleTimerDisabled(on);
    }
}

#[cfg(not(target_os = "ios"))]
fn set_awake(_on: bool) {}

/// For trying things out: another folder, and secrets that are gone with the app.
fn trial_folder() -> Option<PathBuf> {
    std::env::var_os("NUSKUWATCH_TRIAL")
        .filter(|_| cfg!(debug_assertions))
        .map(PathBuf::from)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    nuskuwatch_core::prepare();
    tauri::Builder::default()
        .manage(Published::default())
        .invoke_handler(tauri::generate_handler![
            language,
            status,
            check_now,
            confirm,
            load_config,
            reload_config,
            save_config,
            import_config,
            try_entry,
            dashboard,
            open_on_computer,
            keep_awake
        ])
        .setup(|app| {
            let trial = trial_folder();
            let folder = match &trial {
                Some(folder) => folder.clone(),
                None => app.path().app_config_dir()?,
            };
            log::start(folder.join("nuskuboard.log"), env!("CARGO_PKG_VERSION"));
            let path = folder.join("config.json");
            // The language of the system for problems with the file itself.
            choose_language("system");
            let config = Config::load(&path);
            if let Ok(config) = &config {
                choose_language(&config.settings.language);
            }
            let monitor = Monitor::new(config, Secrets::new(trial.is_some()))
                .without_programs()
                .with_notes(folder.join("logs.json"));
            let monitor: Monitoring = Arc::new(monitor);
            app.manage(Paths { config: path });
            app.manage(monitor.clone());
            let handle = app.handle().clone();
            let own = monitor.clone();
            let id = sync::identity(&folder.join("board.json"));
            tauri::async_runtime::spawn(sync::run(monitor.clone(), id, move |config| {
                let path = &handle.state::<Paths>().config;
                session::adopt(&own, path, config, |config| apply(&handle, config))
            }));
            let handle = app.handle().clone();
            // The page shows everything, so there are no notifications.
            tauri::async_runtime::spawn(monitor.run(move || publish(&handle), |_, _| {}));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running NuskuBoard");
}
