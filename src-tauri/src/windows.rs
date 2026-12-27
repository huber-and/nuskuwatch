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

//! The three windows: the popover at the icon, the settings and the small window that stays on the desktop.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{
    AppHandle, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Rect, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::lang::t;

const WIDTH: f64 = 380.0;
const MAX_HEIGHT: f64 = 620.0;
/// The click on the icon takes the focus first, which closes the popover. It must not open again then.
const SAME_CLICK: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Popover(Mutex<PopoverState>);

#[derive(Default)]
struct PopoverState {
    /// Where the icon was at the last click.
    icon: Option<(PhysicalPosition<f64>, PhysicalSize<f64>)>,
    hidden: Option<Instant>,
}

pub fn create_popover(app: &AppHandle) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, "popover", WebviewUrl::App("popover.html".into()))
        .title("NuskuWatch")
        .inner_size(WIDTH, 200.0)
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .visible(false)
        .build()?;
    let app = app.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::Focused(false) = event {
            hide_popover(&app);
        }
    });
    Ok(())
}

pub fn hide_popover(app: &AppHandle) {
    let Some(window) = app.get_webview_window("popover") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        app.state::<Popover>().0.lock().unwrap().hidden = Some(Instant::now());
        let _ = window.hide();
    }
}

/// A click on the icon.
pub fn toggle_popover(app: &AppHandle, icon: Rect) {
    let Some(window) = app.get_webview_window("popover") else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    {
        let popover = app.state::<Popover>();
        let mut popover = popover.0.lock().unwrap();
        popover.icon = Some((
            icon.position.to_physical(scale),
            icon.size.to_physical(scale),
        ));
        if popover.hidden.is_some_and(|at| at.elapsed() < SAME_CLICK) {
            popover.hidden = None;
            return;
        }
    }
    if window.is_visible().unwrap_or(false) {
        hide_popover(app);
    } else {
        show_popover(app);
    }
}

/// Without a click on the icon before, at the top right.
pub fn show_popover(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("popover") {
        place(app, &window);
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The page knows how much space its list needs.
pub fn resize_popover(app: &AppHandle, height: f64) {
    if let Some(window) = app.get_webview_window("popover") {
        let height = height.clamp(80.0, MAX_HEIGHT);
        let _ = window.set_size(LogicalSize::new(WIDTH, height));
        place(app, &window);
    }
}

fn place(app: &AppHandle, window: &WebviewWindow) {
    let icon = app.state::<Popover>().0.lock().unwrap().icon;
    let monitor = icon
        .and_then(|(at, _)| window.monitor_from_point(at.x, at.y).ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    let (Some(monitor), Ok(size)) = (monitor, window.outer_size()) else {
        return;
    };
    let area = monitor.work_area();
    let corner = (area.position.x, area.position.y);
    let space = (area.size.width, area.size.height);
    let icon = icon.map(|(at, size)| (at.x, at.y, size.width, size.height));
    let gap = 6.0 * monitor.scale_factor();
    let (x, y) = position(corner, space, icon, (size.width, size.height), gap);
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

/// Centred at the icon, below or above it, and always inside the usable part of the screen.
fn position(
    corner: (i32, i32),
    space: (u32, u32),
    icon: Option<(f64, f64, f64, f64)>,
    size: (u32, u32),
    gap: f64,
) -> (i32, i32) {
    let (left, top) = (f64::from(corner.0), f64::from(corner.1));
    let (right, bottom) = (left + f64::from(space.0), top + f64::from(space.1));
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let (x, y) = match icon {
        Some((x, y, icon_width, icon_height)) => {
            let below = y + icon_height + gap;
            let above = y - height - gap;
            let upper_half = y < (top + bottom) / 2.0;
            let x = x + icon_width / 2.0 - width / 2.0;
            (x, if upper_half { below } else { above })
        }
        None => (right, top),
    };
    let inside = |at: f64, from: f64, to: f64| at.min(to - gap).max(from + gap).round() as i32;
    (
        inside(x, left, right - width),
        inside(y, top, bottom - height),
    )
}

pub fn show_settings(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("settings") {
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    let window =
        WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
            .title(t("NuskuWatch – Einstellungen", "NuskuWatch – Settings"))
            .inner_size(760.0, 560.0)
            .min_inner_size(560.0, 400.0)
            .build()?;
    window.set_focus()
}

/// Opens, updates or closes the small window.
pub fn update_mini(app: &AppHandle, visible: bool, on_top: bool) -> tauri::Result<()> {
    match app.get_webview_window("mini") {
        Some(window) if !visible => window.close(),
        Some(window) => window.set_always_on_top(on_top),
        None if !visible => Ok(()),
        None => WebviewWindowBuilder::new(app, "mini", WebviewUrl::App("mini.html".into()))
            .title("NuskuWatch")
            .inner_size(240.0, 140.0)
            .min_inner_size(140.0, 60.0)
            .decorations(false)
            .skip_taskbar(true)
            .always_on_top(on_top)
            .focused(false)
            .build()
            .map(|_| ()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_at_the_icon_and_on_the_screen() {
        let at = |icon| position((0, 25), (1000, 775), icon, (300, 200), 5.0);
        // In a menu bar at the top, then close to the right edge.
        assert_eq!(at(Some((500.0, 0.0, 20.0, 25.0))), (360, 30));
        assert_eq!(at(Some((980.0, 0.0, 20.0, 25.0))), (695, 30));
        // In a task bar at the bottom.
        assert_eq!(at(Some((500.0, 800.0, 20.0, 40.0))), (360, 595));
        assert_eq!(at(None), (695, 30));
        // On a second screen to the left.
        let icon = Some((-100.0, 0.0, 20.0, 25.0));
        assert_eq!(
            position((-1000, 25), (1000, 775), icon, (300, 200), 5.0),
            (-305, 30)
        );
    }
}
