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

//! The icon in the menu bar or the notification area, with its menu.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::icons::icon;
use crate::{publish, starts_at_login, switch_autostart, tell, windows, Monitoring};
use nuskuwatch_core::lang::t;
use nuskuwatch_core::monitor::{now, Status};
use nuskuwatch_core::state::State;

const ID: &str = "status";
const HOUR: i64 = 60 * 60 * 1000;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id(ID)
        .icon(icon(State::Unknown))
        .tooltip("NuskuWatch")
        .menu(&menu(app, false)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| choose(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                windows::toggle_popover(tray.app_handle(), rect);
            }
        })
        .build(app)?;
    Ok(())
}

fn menu(app: &AppHandle, muted: bool) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let tick = |id: &str, text: &str, on: bool| {
        CheckMenuItem::with_id(app, id, text, true, on, None::<&str>)
    };
    Menu::with_items(
        app,
        &[
            &item("open", t("Status anzeigen", "Show status"))?,
            &item("check", t("Jetzt prüfen", "Check now"))?,
            &PredefinedMenuItem::separator(app)?,
            &tick(
                "mute",
                t("Meldungen 1 Stunde stumm", "Mute notifications for 1 hour"),
                muted,
            )?,
            &tick(
                "autostart",
                t("Bei der Anmeldung starten", "Start at login"),
                starts_at_login(app),
            )?,
            &PredefinedMenuItem::separator(app)?,
            &item("settings", t("Einstellungen …", "Settings …"))?,
            &item("quit", t("NuskuWatch beenden", "Quit NuskuWatch"))?,
        ],
    )
}

fn choose(app: &AppHandle, id: &str) {
    let monitor = app.state::<Monitoring>();
    match id {
        "open" => windows::show_popover(app),
        "check" => monitor.check_now(None),
        "mute" => {
            let muted = monitor.status().muted_until.is_some();
            monitor.mute((!muted).then(|| now() + HOUR));
            publish(app);
        }
        "autostart" => {
            if let Err(error) = switch_autostart(app, !starts_at_login(app)) {
                let title = t("Start bei der Anmeldung", "Start at login");
                tell(app, title, &error);
            }
        }
        "settings" => {
            // On Windows, a new window must not be made inside of an event.
            let app = app.clone();
            tauri::async_runtime::spawn(async move { windows::show_settings(&app) });
        }
        "quit" => app.exit(0),
        _ => (),
    }
    // The system has toggled the tick by itself.
    refresh_menu(app);
}

pub fn refresh_menu(app: &AppHandle) {
    let muted = app.state::<Monitoring>().status().muted_until.is_some();
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(ID), menu(app, muted)) {
        let _ = tray.set_menu(Some(menu));
    }
}

pub fn show(app: &AppHandle, status: &Status) {
    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };
    let _ = tray.set_icon(Some(icon(status.overall)));
    let _ = tray.set_tooltip(Some(tooltip(status)));
}

fn tooltip(status: &Status) -> String {
    let count = |state| {
        status
            .entries
            .iter()
            .filter(|it| it.state() == state)
            .count()
    };
    let parts = [
        (State::Down, t("gestört", "down")),
        (State::Warning, t("mit Warnung", "with a warning")),
        (State::Unknown, t("unbekannt", "unknown")),
    ];
    let parts: Vec<String> = parts
        .into_iter()
        .map(|(state, text)| (count(state), text))
        .filter(|(count, _)| *count > 0)
        .map(|(count, text)| format!("{count} {text}"))
        .collect();
    if status.entries.is_empty() {
        "NuskuWatch".into()
    } else if parts.is_empty() {
        t("NuskuWatch: alles in Ordnung", "NuskuWatch: all is well").into()
    } else {
        format!("NuskuWatch: {}", parts.join(", "))
    }
}
