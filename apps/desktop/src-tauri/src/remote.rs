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

//! Listens to NuskuBoard, if the user has allowed it: takes over what it found and opens pages for it.

#[cfg(target_os = "macos")]
use std::time::Duration;

use std::collections::HashMap;

use nuskuwatch_core::config;
use nuskuwatch_core::lang::t;
use nuskuwatch_core::monitor::blocking;
use nuskuwatch_core::remote::{self, Message, Reply, Request, PORT};
use nuskuwatch_core::session;
use nuskuwatch_core::sync::{Desk, Report};
use serde::Serialize;
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

use crate::{apply, publish, Monitoring, Paths};

/// The name of the code in the keychain.
const HOLDER: (&str, &str) = ("remote", "nuskuboard");

#[derive(Default)]
pub struct Remote(Mutex<Option<JoinHandle<()>>>);

/// What the user types into NuskuBoard.
#[derive(Serialize)]
pub struct Pairing {
    host: String,
    code: String,
}

/// Starts or stops listening, as the settings say.
pub async fn follow_settings(app: &AppHandle) -> Result<(), String> {
    let remote = app.state::<Remote>();
    // Held until it is done: the settings can change and be shown at the same time.
    let mut task = remote.0.lock().await;
    let on = app.state::<Monitoring>().config().settings.remote;
    if !on {
        stop(&mut task).await;
    } else if task.is_none() {
        *task = Some(start(app).await?);
    }
    Ok(())
}

/// The port is free after that.
async fn stop(task: &mut Option<JoinHandle<()>>) {
    if let Some(task) = task.take() {
        task.abort();
        let _ = task.await;
    }
}

async fn start(app: &AppHandle) -> Result<JoinHandle<()>, String> {
    let code = code(app).await?;
    let listener = TcpListener::bind(("0.0.0.0", PORT))
        .await
        .map_err(|error| {
            t(
                format!("Der Port {PORT} für NuskuBoard ist nicht frei: {error}"),
                format!("The port {PORT} for NuskuBoard is not free: {error}"),
            )
        })?;
    let handle = app.clone();
    Ok(tauri::async_runtime::spawn(async move {
        let hear = |message| {
            let app = handle.clone();
            async move { hear(app, message).await }
        };
        if let Err(error) = remote::serve(listener, &code, hear).await {
            eprintln!("nuskuwatch: {error}");
        }
    }))
}

/// Made when it is needed for the first time.
async fn code(app: &AppHandle) -> Result<String, String> {
    let monitor = app.state::<Monitoring>().inner().clone();
    let (holder, server) = HOLDER;
    blocking(move || {
        if let Some(code) = monitor.secrets.get(holder, server)? {
            return Ok(code);
        }
        let code = remote::new_code();
        monitor.secrets.set(holder, server, Some(&code))?;
        Ok(code)
    })
    .await
}

async fn hear(app: AppHandle, message: Message) -> Result<Reply, String> {
    match message {
        Message::Open(request) => open(&app, &request).map(|()| Reply::Opened),
        // It may write files.
        Message::Report(report) => blocking(move || follow(&app, report)).await,
    }
}

fn follow(app: &AppHandle, report: Report) -> Result<Reply, String> {
    let monitor = app.state::<Monitoring>();
    let path = &app.state::<Paths>().config;
    let keep = || {
        let aside = path.with_file_name("config.before-sync.json");
        let copied = if path.exists() {
            std::fs::copy(path, aside).map(|_| ())
        } else {
            Ok(())
        };
        copied.map_err(|error| error.to_string())
    };
    let store = |config| {
        session::save(&monitor, path, config, &HashMap::new(), |config| {
            apply(app, config)
        })
    };
    let news = app.state::<Desk>().hear(&monitor, report, keep, store)?;
    publish(app);
    Ok(Reply::News(news))
}

fn open(app: &AppHandle, request: &Request) -> Result<(), String> {
    let monitor = app.state::<Monitoring>();
    let link = match request {
        Request::Link { id } => monitor.link(id, None),
        Request::Dashboard { id, span } => monitor.dashboard_link(id, *span),
    };
    let link = link.ok_or_else(|| {
        t(
            "NuskuWatch auf dem Computer kennt dazu keine Seite. Haben beide dieselben Einträge?",
            "NuskuWatch on the computer knows no page for this. Do both have the same entries?",
        )
    })?;
    let url = config::web_address(&link)?;
    app.opener()
        .open_url(url.as_str(), None::<&str>)
        .map_err(|error| error.to_string())
}

/// None while it is turned off.
pub async fn pairing(app: &AppHandle) -> Result<Option<Pairing>, String> {
    if !app.state::<Monitoring>().config().settings.remote {
        return Ok(None);
    }
    follow_settings(app).await?;
    Ok(Some(Pairing {
        host: blocking(host).await,
        code: code(app).await?,
    }))
}

/// Whoever had the old code is locked out.
pub async fn renew_pairing(app: &AppHandle) -> Result<(), String> {
    let monitor = app.state::<Monitoring>().inner().clone();
    let (holder, server) = HOLDER;
    blocking(move || {
        monitor
            .secrets
            .set(holder, server, Some(&remote::new_code()))
    })
    .await?;
    stop(&mut *app.state::<Remote>().0.lock().await).await;
    follow_settings(app).await
}

/// The name under which others in the network find this computer.
fn host() -> String {
    #[cfg(target_os = "macos")]
    {
        let mut command = std::process::Command::new("/usr/sbin/scutil");
        command.args(["--get", "LocalHostName"]);
        let found = nuskuwatch_core::process::run(command, Duration::from_secs(5)).ok();
        let name = found.flatten().map(|it| it.stdout.trim().to_string());
        name.filter(|it| !it.is_empty())
            .map(|it| format!("{it}.local"))
            .unwrap_or_default()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let name = std::env::var("COMPUTERNAME").unwrap_or_default();
        if name.is_empty() {
            name
        } else {
            format!("{}.local", name.to_lowercase())
        }
    }
}
