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

/** The commands of the Rust backend in `src-tauri/src/lib.rs`, with their arguments and result. */
export interface Series {
  readonly name: string;
  /** Seconds since 1970 and the value. */
  readonly points: ReadonlyArray<readonly [time: number, value: number]>;
}

/** A line of a log. */
export interface Row {
  /** Milliseconds since 1970. */
  readonly time: number;
  /** As the log says it, such as `WARN`. May be empty. */
  readonly level: string;
  readonly service: string;
  readonly message: string;
  /** What else there is to read, such as a stack trace. */
  readonly detail: string;
}

export interface Panel {
  readonly title: string;
  readonly kind: 'lines' | 'stat' | 'log';
  /** Of 24 columns. */
  readonly width: number;
  /** As Grafana calls it, such as `bytes`. */
  readonly unit: string;
  readonly decimals: number | null;
  readonly min: number | null;
  readonly max: number | null;
  /** How to get one value out of many, such as `lastNotNull`. */
  readonly calc: string;
  readonly steps: ReadonlyArray<{ readonly value: number | null; readonly color: string }>;
  /** Seconds between two points. A larger distance is a gap. */
  readonly step: number;
  readonly series: readonly Series[];
  /** The newest first. */
  readonly rows: readonly Row[];
  /** How many lines there are beyond those. Of a log, only that there are some. */
  readonly more: number;
  readonly error: string | null;
}

/** What a Grafana dashboard shows. Times are seconds since 1970. */
export interface Charts {
  readonly title: string;
  readonly from: number;
  readonly to: number;
  /** Seconds until the dashboard wants to be asked again. */
  readonly refresh: number;
  readonly panels: readonly Panel[];
  /** Titles of what cannot be shown here. */
  readonly skipped: readonly string[];
}

export interface Backend extends SharedBackend {
  /** The content of a `config.json`. */
  import_config: [{ text: string }, void];
  /** The charts behind an entry for the last `span` seconds. */
  dashboard: [{ id: string; span: number }, Charts];
  /** Keeps the screen on. */
  keep_awake: [{ on: boolean }, void];
}

export type BackendCommand = keyof Backend;

export const call = caller<Backend>();
export const on = listener<SharedEvents>();

/** All command names, checked against `generate_handler!` in `src-tauri/src/lib.rs` by a test. */
export const BACKEND_COMMANDS = Object.keys({
  language: 1, status: 1, check_now: 1, confirm: 1, load_config: 1, reload_config: 1, save_config: 1, try_entry: 1, import_config: 1, keep_awake: 1, dashboard: 1,
} satisfies Record<BackendCommand, 1>) as BackendCommand[];
