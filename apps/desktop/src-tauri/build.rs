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

/// Without this list, every page could call all of them. The files in `capabilities` say which page may call what.
const COMMANDS: &[&str] = &[
    "language",
    "status",
    "check_now",
    "confirm",
    "mute",
    "load_config",
    "reload_config",
    "save_config",
    "set_autostart",
    "try_entry",
    "open_link",
    "open_log",
    "log_problem",
    "kube_contexts",
    "kube_namespaces",
    "kube_workloads",
    "dashboard",
    "show_settings",
    "show_dashboard",
    "shown_dashboard",
    "hide_popover",
    "resize_popover",
    "updates",
    "allow_updates",
    "check_updates",
    "install_update",
    "pairing",
    "renew_pairing",
];

fn main() {
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    let attributes = tauri_build::Attributes::new().app_manifest(manifest);
    tauri_build::try_build(attributes).expect("the app can be built");
}
