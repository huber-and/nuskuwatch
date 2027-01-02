/*
 * Copyright 2026 Andreas Huber
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * @author Andreas Huber
 */

import {
  caller, listener, type ConfigView as SharedConfigView, type KubeBackend, type SharedBackend, type SharedEvents,
} from '@nuskuwatch/ui/platform/backend';

export interface Updates {
  /** A build without a public key cannot verify updates, so it does not look for any. */
  readonly supported: boolean;
  /** The user has not said yet whether the app may look by itself. */
  readonly ask: boolean;
  readonly current: string;
  /** The new version, if there is one. */
  readonly version: string | null;
  readonly step: 'checking' | 'downloading' | 'installing' | null;
  readonly percent: number | null;
}

/** What the user types into NuskuBoard. */
export interface Pairing {
  readonly host: string;
  readonly code: string;
}

export interface ConfigView extends SharedConfigView {
  readonly autostart: boolean;
}

/**
 * The commands of the Rust backend in `src-tauri/src`, with their arguments and result. The stand-in in
 * `dev/mock-tauri.ts` serves the same table, so the compiler finds a command that one side lacks.
 */
export interface Backend extends SharedBackend, KubeBackend {
  load_config: [void, ConfigView];
  mute: [{ until: number | null }, void];
  set_autostart: [{ on: boolean }, void];
  open_link: [{ id: string; detail: number | null }, void];
  open_log: [{ id: string; detail: number | null; zone: number }, void];
  log_problem: [void, string | null];
  /** Null while NuskuBoard may not open pages here. */
  pairing: [void, Pairing | null];
  /** Makes a new code. The old one is of no use any more. */
  renew_pairing: [void, void];
  show_settings: [void, void];
  /** Opens the window with the charts behind an entry. */
  show_dashboard: [{ id: string }, void];
  /** The entry that window is about. */
  shown_dashboard: [void, string | null];
  hide_popover: [void, void];
  resize_popover: [{ height: number }, void];
  updates: [void, Updates];
  allow_updates: [{ on: boolean }, void];
  check_updates: [void, void];
  /** Restarts the app if it works. */
  install_update: [void, void];
}

export type BackendCommand = keyof Backend;

export interface Events extends SharedEvents {
  /** Switched in the menu or the settings. */
  autostart: boolean;
  /** Another system was chosen for the window with the charts. */
  dashboard: null;
  updates: Updates;
}

export const call = caller<Backend>();
export const on = listener<Events>();

/** All command names, checked against `generate_handler!` in `src-tauri/src/main.rs` by a test. */
export const BACKEND_COMMANDS = Object.keys({
  language: 1, status: 1, check_now: 1, confirm: 1, mute: 1, load_config: 1, reload_config: 1, save_config: 1, set_autostart: 1,
  try_entry: 1, open_link: 1, open_log: 1, log_problem: 1, kube_contexts: 1, kube_namespaces: 1, kube_workloads: 1,
  dashboard: 1, show_settings: 1, show_dashboard: 1, shown_dashboard: 1, hide_popover: 1, resize_popover: 1, updates: 1, allow_updates: 1, check_updates: 1, install_update: 1, pairing: 1, renew_pairing: 1,
} satisfies Record<BackendCommand, 1>) as BackendCommand[];
