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

import { caller, listener, type SharedBackend, type SharedEvents } from '@nuskuwatch/ui/platform/backend';

/** Of an entry. The computer takes the address from its own configuration. */
export type Page =
  | { readonly open: 'link'; readonly id: string }
  | { readonly open: 'dashboard'; readonly id: string; readonly span: number };

/** The commands of the Rust backend in `src-tauri/src/lib.rs`, with their arguments and result. */
export interface Backend extends SharedBackend {
  /** The content of a `config.json`. */
  import_config: [{ text: string }, void];
  /** Opens a page on the computer of the settings. */
  open_on_computer: [{ request: Page }, void];
  /** Keeps the screen on. */
  keep_awake: [{ on: boolean }, void];
}

export type BackendCommand = keyof Backend;

export const call = caller<Backend>();
export const on = listener<SharedEvents>();

/** All command names, checked against `generate_handler!` in `src-tauri/src/lib.rs` by a test. */
export const BACKEND_COMMANDS = Object.keys({
  language: 1, status: 1, check_now: 1, confirm: 1, load_config: 1, reload_config: 1, save_config: 1, try_entry: 1, import_config: 1, keep_awake: 1, dashboard: 1, open_on_computer: 1,
} satisfies Record<BackendCommand, 1>) as BackendCommand[];
