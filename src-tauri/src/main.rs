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

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod checks;
mod config;
mod icons;
mod kubectl;
mod lang;
mod monitor;
mod nabuedit;
mod notify;
mod process;
mod secrets;
mod state;
mod tray;
mod updates;
mod windows;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_window_state::StateFlags;

use config::{Config, Entry, UpdateCheck};
use kubectl::Kubectl;
use lang::t;
use monitor::{Monitor, Status};
use secrets::Secrets;
use state::{Detail, Outcome};
use updates::Updates;

pub type Monitoring = Arc<Monitor>;

struct Paths {
    config: PathBuf,
}

/// The last status that was sent, because most checks change nothing worth drawing.
#[derive(Default)]
struct Published(Mutex<Option<Status>>);

/// Tells the windows and the icon what is known now.
pub fn publish(app: &AppHandle) {
    let handle = app.clone();
    // Only there, one after another. The icon waits for the main thread, so another thread must not hold a lock then.
    let _ = app.run_on_main_thread(move || publish_now(&handle));
}

fn publish_now(app: &AppHandle) {
    let status = app.state::<Monitoring>().status();
    let last = {
        let published = app.state::<Published>();
        let mut last = published.0.lock().unwrap();
        if last.as_ref() == Some(&status) {
            return;
        }
        last.replace(status.clone())
    };
    let muted = |status: &Status| status.muted_until.is_some();
    if last.as_ref().is_some_and(|it| muted(it) != muted(&status)) {
        let app = app.clone();
        // Not from inside the menu's own event.
        tauri::async_runtime::spawn(async move { tray::refresh_menu(&app) });
    }
    tray::show(app, &status);
    let _ = app.emit("status", &status);
}

/// Writes the configuration and puts it to use.
fn store(app: &AppHandle, config: Config) -> Result<(), String> {
    let monitor = app.state::<Monitoring>();
    if let Some(problem) = monitor.problem() {
        return Err(t(
            format!("Die Datei ist ungültig und wird nicht überschrieben: {problem}"),
            format!("The file is invalid and will not be overwritten: {problem}"),
        ));
    }
    config.validate()?;
    config.save(&app.state::<Paths>().config)?;
    apply(app, config);
    Ok(())
}

fn apply(app: &AppHandle, config: Config) {
    choose_language(&config.settings.language);
    app.state::<Monitoring>().replace(config);
    tray::refresh_menu(app);
    publish(app);
    let _ = app.emit("config", ());
    updates::publish(app);
}

fn choose_language(setting: &str) {
    lang::choose(setting, &sys_locale::get_locale().unwrap_or_default());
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
fn mute(app: AppHandle, monitor: tauri::State<Monitoring>, until: Option<i64>) {
    monitor.mute(until);
    publish(&app);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConfigView {
    config: Config,
    path: PathBuf,
    problem: Option<String>,
    autostart: bool,
    /// Those that have one. The secrets themselves stay here.
    secrets: Vec<String>,
}

#[tauri::command(async)]
fn load_config(app: AppHandle, monitor: tauri::State<Monitoring>) -> ConfigView {
    let config = monitor.config();
    let holders = config.secret_holders().into_iter();
    ConfigView {
        secrets: holders
            .filter(|(holder, server)| matches!(monitor.secrets.get(holder, server), Ok(Some(_))))
            .map(|(holder, _)| holder)
            .collect(),
        config,
        path: app.state::<Paths>().config.clone(),
        problem: monitor.problem(),
        autostart: starts_at_login(&app),
    }
}

/// Reads the file again after the user has repaired it.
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
    config: Config,
    secrets: HashMap<String, String>,
) -> Result<(), String> {
    let monitor = app.state::<Monitoring>().inner().clone();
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
    store(&app, config)?;
    for (holder, server) in secrets::unused(old, &new) {
        // It stays bound to its server, so a leftover does no harm.
        if let Err(error) = monitor.secrets.set(&holder, &server, None) {
            eprintln!("nuskuwatch: {error}");
        }
    }
    Ok(())
}

#[tauri::command(async)]
fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    switch_autostart(&app, on)
}

pub fn starts_at_login(app: &AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

/// The menu and the settings both show it.
pub fn switch_autostart(app: &AppHandle, on: bool) -> Result<(), String> {
    if starts_at_login(app) == on {
        return Ok(());
    }
    let launcher = app.autolaunch();
    let result = if on {
        launcher.enable()
    } else {
        launcher.disable()
    };
    result.map_err(|error| error.to_string())?;
    tray::refresh_menu(app);
    let _ = app.emit("autostart", on);
    Ok(())
}

pub fn tell(app: &AppHandle, title: &str, text: &str) {
    let message = app.notification().builder().title(title).body(text);
    if let Err(error) = message.show() {
        eprintln!("nuskuwatch: {error}");
    }
}

/// Tries an entry before it is stored. A stored secret is only used for the server it belongs to.
#[tauri::command]
async fn try_entry(
    monitor: tauri::State<'_, Monitoring>,
    entry: Entry,
    config: Config,
    secret: Option<String>,
) -> Result<Outcome, String> {
    entry.validate(&config.grafana)?;
    let trial = Config {
        entries: vec![entry.clone()],
        ..config
    };
    let monitor = monitor.inner().clone();
    let secrets = Secrets::new(true);
    for (holder, server) in trial.secret_holders() {
        let own = holder == format!("check:{}", entry.id);
        let secret = match &secret {
            Some(secret) if own => Some(secret.clone()),
            _ => {
                let (monitor, holder, server) = (monitor.clone(), holder.clone(), server.clone());
                let get = move || monitor.secrets.get(&holder, &server);
                tauri::async_runtime::spawn_blocking(get)
                    .await
                    .map_err(|error| error.to_string())??
            }
        };
        secrets.set(&holder, &server, secret.as_deref())?;
    }
    let trial_monitor = Monitor::new(Ok(Config::default()), secrets);
    Ok(trial_monitor.try_out(entry, trial).await)
}

#[tauri::command]
fn open_link(
    app: AppHandle,
    monitor: tauri::State<Monitoring>,
    id: String,
    detail: Option<usize>,
) -> Result<(), String> {
    let Some(link) = monitor.link(&id, detail) else {
        return Ok(());
    };
    let url = config::web_address(&link)?;
    windows::hide_popover(&app);
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|error| error.to_string())
}

/// Shows the log in NabuEdit, from the moment something went wrong.
#[tauri::command(async)]
fn open_log(
    monitor: tauri::State<Monitoring>,
    id: String,
    detail: Option<usize>,
) -> Result<(), String> {
    let program = nabuedit::find(&monitor.config().settings.nabuedit)?;
    let (log, seconds) = monitor
        .log(&id, detail)
        .ok_or_else(|| t("Kein Log zugeordnet", "No log assigned"))?;
    nabuedit::show(&program, &log, seconds)
}

/// Why logs cannot be shown, if so.
#[tauri::command(async)]
fn log_problem(monitor: tauri::State<Monitoring>) -> Option<String> {
    nabuedit::find(&monitor.config().settings.nabuedit).err()
}

#[tauri::command(async)]
fn kube_contexts(kubectl: String, kubeconfig: String) -> Result<Value, String> {
    let kubectl = Kubectl {
        program: kubectl,
        kubeconfig,
    };
    kubectl.contexts()
}

#[tauri::command(async)]
fn kube_namespaces(
    kubectl: String,
    kubeconfig: String,
    context: String,
) -> Result<Vec<String>, String> {
    let kubectl = Kubectl {
        program: kubectl,
        kubeconfig,
    };
    kubectl.namespaces(&context)
}

#[tauri::command(async)]
fn kube_workloads(
    kubectl: String,
    kubeconfig: String,
    context: String,
    namespace: String,
) -> Result<Vec<Detail>, String> {
    let kubectl = Kubectl {
        program: kubectl,
        kubeconfig,
    };
    checks::workloads::fetch(&kubectl, &context, &namespace).map_err(kubectl::Problem::text)
}

#[tauri::command]
fn show_settings(app: AppHandle) -> Result<(), String> {
    windows::hide_popover(&app);
    windows::show_settings(&app).map_err(|error| error.to_string())
}

#[tauri::command]
fn hide_popover(app: AppHandle) {
    windows::hide_popover(&app);
}

#[tauri::command]
fn resize_popover(app: AppHandle, height: f64) {
    windows::resize_popover(&app, height);
}

#[tauri::command]
fn updates(app: AppHandle) -> updates::View {
    updates::view(&app)
}

/// The answer to whether the app may look for new versions by itself.
#[tauri::command(async)]
fn allow_updates(app: AppHandle, on: bool) -> Result<(), String> {
    let mut config = app.state::<Monitoring>().config();
    config.settings.update_check = if on {
        UpdateCheck::On
    } else {
        UpdateCheck::Off
    };
    store(&app, config)
}

#[tauri::command]
async fn check_updates(app: AppHandle) -> Result<(), String> {
    updates::check(&app).await
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    updates::install(&app).await
}

/// For trying things out: another folder, and secrets that are gone with the app.
fn trial_folder() -> Option<PathBuf> {
    std::env::var_os("NUSKUWATCH_TRIAL")
        .filter(|_| cfg!(debug_assertions))
        .map(PathBuf::from)
}

fn main() {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("the first and only provider");

    let builder = tauri::Builder::default();
    // macOS starts an app only once by itself. This plugin has to come first.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        windows::show_popover(app);
    }));

    let app = builder
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::POSITION | StateFlags::SIZE)
                .with_denylist(&["popover"])
                .build(),
        )
        .manage(windows::Popover::default())
        .manage(Published::default())
        .manage(Updates::default())
        .invoke_handler(tauri::generate_handler![
            language,
            status,
            check_now,
            mute,
            load_config,
            reload_config,
            save_config,
            set_autostart,
            try_entry,
            open_link,
            open_log,
            log_problem,
            kube_contexts,
            kube_namespaces,
            kube_workloads,
            show_settings,
            hide_popover,
            resize_popover,
            updates,
            allow_updates,
            check_updates,
            install_update
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let trial = trial_folder();
            let folder = match &trial {
                Some(folder) => folder.clone(),
                None => app.path().app_config_dir()?,
            };
            let path = folder.join("config.json");
            // The language of the system for problems with the file itself.
            choose_language("system");
            let config = Config::load(&path);
            let settings = config.as_ref().map(|it| it.settings.clone());
            let settings = settings.unwrap_or_default();
            choose_language(&settings.language);
            let first_start = matches!(&config, Ok(config) if config.entries.is_empty());
            let broken = config.is_err();

            let mut secrets = Secrets::new(trial.is_some());
            if let Ok(config) = &config {
                secrets.expect_unbound(config.secret_holders());
            }
            let monitor: Monitoring = Arc::new(Monitor::new(config, secrets));
            app.manage(Paths { config: path });
            app.manage(monitor.clone());
            let handle = app.handle();
            windows::create_popover(handle)?;
            tray::create(handle)?;
            if first_start || broken {
                windows::show_settings(handle)?;
            }

            tauri::async_runtime::spawn(updates::run(handle.clone()));
            let (publisher, teller) = (handle.clone(), handle.clone());
            tauri::async_runtime::spawn(monitor.run(
                move || publish(&publisher),
                move |title, text| tell(&teller, title, text),
            ));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while starting NuskuWatch");
    app.run(|_app, event| {
        // Opened again, such as from Spotlight. The icon may be hidden for lack of space.
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen { .. } = event {
            windows::show_popover(_app);
        }
        // The icon stays when the last window is closed. Quitting has a code.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}
