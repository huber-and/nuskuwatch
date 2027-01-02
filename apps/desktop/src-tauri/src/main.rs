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

mod icons;
mod nabuedit;
mod remote;
mod tray;
mod updates;
mod windows;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use nuskuwatch_core::config::{self, Config, Entry, UpdateCheck};
use nuskuwatch_core::dashboard::Dashboard;
use nuskuwatch_core::kubectl::{self, Kubectl};
use nuskuwatch_core::lang::{self, t};
use nuskuwatch_core::log;
use nuskuwatch_core::monitor::{blocking, Monitor, Status};
use nuskuwatch_core::secrets::Secrets;
use nuskuwatch_core::session::{self, choose_language};
use nuskuwatch_core::state::{Detail, Outcome};
use nuskuwatch_core::sync::Desk;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_window_state::StateFlags;

use remote::Pairing;
use updates::Updates;

pub type Monitoring = Arc<Monitor>;

struct Paths {
    config: PathBuf,
}

/// The last status that was sent, because most checks change nothing worth drawing.
#[derive(Default)]
struct Published(Mutex<Option<Status>>);

/// The entry whose charts are shown.
#[derive(Default)]
struct ShownDashboard(Mutex<Option<String>>);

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
    session::write(&monitor, &app.state::<Paths>().config, &config)?;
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
    follow_remote(app);
}

fn follow_remote(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The settings show it as well.
        if let Err(error) = remote::follow_settings(&app).await {
            log::note(&error.to_string());
        }
    });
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

#[tauri::command]
fn mute(app: AppHandle, monitor: tauri::State<Monitoring>, until: Option<i64>) {
    monitor.mute(until);
    publish(&app);
}

#[derive(Serialize)]
struct ConfigView {
    #[serde(flatten)]
    shared: session::ConfigView,
    autostart: bool,
}

#[tauri::command(async)]
fn load_config(app: AppHandle, monitor: tauri::State<Monitoring>) -> ConfigView {
    ConfigView {
        shared: session::view(&monitor, &app.state::<Paths>().config),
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
    let monitor = app.state::<Monitoring>();
    let path = &app.state::<Paths>().config;
    session::save(&monitor, path, config, &secrets, |config| {
        apply(&app, config);
    })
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
        log::note(&error.to_string());
    }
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

/// Shows the log in NabuEdit, from the moment something went wrong. `zone` is the offset of the local time in minutes.
#[tauri::command]
async fn open_log(
    app: AppHandle,
    monitor: tauri::State<'_, Monitoring>,
    id: String,
    detail: Option<usize>,
    zone: i32,
) -> Result<(), String> {
    let program = nabuedit::find(&monitor.config().settings.nabuedit)?;
    if let Some((log, seconds)) = monitor.log(&id, detail) {
        return blocking(move || nabuedit::show(&program, &log, seconds)).await;
    }
    let live = monitor.live(&id, zone).await;
    let live = live.ok_or_else(|| t("Kein Log zugeordnet", "No log assigned"))?;
    let (title, tail, found) = live?;
    let name = title.clone();
    let failed = move |error: &str| tell(&app, &name, error);
    nabuedit::stream(program, title, tail, found, failed).await
}

/// What the user types into NuskuBoard. None while it is not connected.
#[tauri::command]
async fn pairing(app: AppHandle) -> Result<Option<Pairing>, String> {
    remote::pairing(&app).await
}

#[tauri::command]
async fn renew_pairing(app: AppHandle) -> Result<(), String> {
    remote::renew_pairing(&app).await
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
    nuskuwatch_core::checks::workloads::fetch(&kubectl, &context, &namespace)
        .map_err(kubectl::Problem::text)
}

/// The charts behind an entry for the last `span` seconds.
#[tauri::command]
async fn dashboard(
    monitor: tauri::State<'_, Monitoring>,
    id: String,
    span: i64,
) -> Result<Dashboard, String> {
    monitor.dashboard(&id, span).await
}

// Not on the main thread: on Windows, a new window would wait there for itself.
#[tauri::command(async)]
fn show_settings(app: AppHandle) -> Result<(), String> {
    windows::hide_popover(&app);
    windows::show_settings(&app).map_err(|error| error.to_string())
}

#[tauri::command(async)]
fn show_dashboard(app: AppHandle, id: String) -> Result<(), String> {
    app.state::<ShownDashboard>().0.lock().unwrap().replace(id);
    windows::hide_popover(&app);
    let _ = app.emit("dashboard", ());
    windows::show_dashboard(&app).map_err(|error| error.to_string())
}

/// What the window with the charts is about. It asks when it opens and when another system is chosen.
#[tauri::command]
fn shown_dashboard(shown: tauri::State<ShownDashboard>) -> Option<String> {
    shown.0.lock().unwrap().clone()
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

fn context<R: tauri::Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

fn main() {
    nuskuwatch_core::prepare();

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
        .manage(ShownDashboard::default())
        .manage(Updates::default())
        .manage(remote::Remote::default())
        .invoke_handler(tauri::generate_handler![
            language,
            status,
            check_now,
            confirm,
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
            dashboard,
            show_settings,
            show_dashboard,
            shown_dashboard,
            hide_popover,
            resize_popover,
            updates,
            allow_updates,
            check_updates,
            install_update,
            pairing,
            renew_pairing
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let trial = trial_folder();
            let folder = match &trial {
                Some(folder) => folder.clone(),
                None => app.path().app_config_dir()?,
            };
            log::start(folder.join("nuskuwatch.log"), env!("CARGO_PKG_VERSION"));
            let path = folder.join("config.json");
            // The language of the system for problems with the file itself.
            choose_language("system");
            let config = Config::load(&path);
            let settings = config.as_ref().map(|it| it.settings.clone());
            let settings = settings.unwrap_or_default();
            choose_language(&settings.language);
            let first_start = matches!(&config, Ok(config) if config.entries.is_empty());
            let broken = config.is_err();

            let secrets = Secrets::new(trial.is_some());
            let monitor: Monitoring =
                Arc::new(Monitor::new(config, secrets).with_notes(folder.join("logs.json")));
            app.manage(Paths { config: path });
            app.manage(Desk::new(folder.join("sync.json")));
            app.manage(monitor.clone());
            let handle = app.handle();
            windows::create_popover(handle)?;
            tray::create(handle)?;
            if first_start || broken {
                windows::show_settings(handle)?;
            }

            tauri::async_runtime::spawn(updates::run(handle.clone()));
            follow_remote(handle);
            let (publisher, teller) = (handle.clone(), handle.clone());
            tauri::async_runtime::spawn(monitor.run(
                move || publish(&publisher),
                move |title, text| tell(&teller, title, text),
            ));
            Ok(())
        })
        .build(context())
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

#[cfg(test)]
mod tests {
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{get_ipc_response, mock_builder, INVOKE_KEY};
    use tauri::webview::InvokeRequest;
    use tauri::WebviewWindowBuilder;

    /// Nothing answers here, so a command that is allowed is not found.
    #[test]
    fn a_page_can_only_call_what_it_needs() {
        let app = mock_builder().build(super::context()).unwrap();
        let address = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        for (page, command, allowed) in [
            ("popover", "open_link", true),
            ("popover", "save_config", false),
            ("popover", "kube_contexts", false),
            ("popover", "pairing", false),
            ("dashboard", "dashboard", true),
            ("dashboard", "status", true),
            ("dashboard", "save_config", false),
            ("dashboard", "open_log", false),
            ("settings", "save_config", true),
            ("settings", "kube_contexts", true),
        ] {
            let window = tauri::Manager::get_webview_window(&app, page).unwrap_or_else(|| {
                let window = WebviewWindowBuilder::new(&app, page, Default::default());
                window.build().unwrap()
            });
            let request = InvokeRequest {
                cmd: command.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: address.parse().unwrap(),
                body: InvokeBody::default(),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            };
            let error = get_ipc_response(&window, request).unwrap_err().to_string();
            assert_eq!(
                error.contains("not found"),
                allowed,
                "{page} {command}: {error}"
            );
        }
    }
}
