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

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { Locale } from '../core/i18n';

export type State = 'ok' | 'warning' | 'down' | 'unknown' | 'paused';
export type Kind = Check['type'];

/** One of several things behind an entry, such as a Deployment or an alert rule. */
export interface Detail {
  readonly name: string;
  readonly state: State;
  readonly message: string;
  readonly link: string | null;
  /** Such as `deployment/shop`. It has a log. */
  readonly workload: string | null;
}

export interface Outcome {
  readonly state: State;
  readonly message: string;
  readonly latencyMs: number | null;
  /** When it happened, if a check found it only later, such as after the computer slept. */
  readonly at: number | null;
  readonly details: readonly Detail[];
}

/** Times are milliseconds since 1970. */
export interface EntryStatus {
  readonly id: string;
  readonly name: string;
  readonly group: string;
  readonly kind: Kind;
  readonly state: State;
  readonly since: number;
  readonly checked: number | null;
  readonly checking: boolean;
  /** The last look failed, but that does not count yet. */
  readonly unconfirmed: boolean;
  readonly outcome: Outcome | null;
  readonly link: string | null;
  readonly hasLog: boolean;
}

export interface Status {
  readonly overall: State;
  readonly entries: readonly EntryStatus[];
  readonly mutedUntil: number | null;
  /** Why there is no usable configuration. */
  readonly problem: string | null;
}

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

export interface Settings {
  language: string;
  interval: number;
  failures: number;
  notifications: boolean;
  updateCheck: 'ask' | 'on' | 'off';
  kubectl: string;
  kubeconfig: string;
  nabuedit: string;
}

export interface Grafana {
  id: string;
  name: string;
  url: string;
}

export type Log =
  | { readonly type: 'file'; readonly path: string }
  | { readonly type: 'workload'; readonly context: string; readonly namespace: string; readonly workload: string };

export type Check =
  | {
      readonly type: 'http';
      readonly url: string;
      readonly head: boolean;
      readonly status: string;
      readonly contains: string;
      readonly jsonPath: string;
      readonly jsonValue: string;
      readonly slowMs: number;
      readonly auth: 'none' | 'bearer' | 'basic';
      readonly user: string;
    }
  | { readonly type: 'tcp'; readonly host: string; readonly port: number }
  | { readonly type: 'tls'; readonly host: string; readonly port: number; readonly warnDays: number }
  | { readonly type: 'ping'; readonly host: string }
  | { readonly type: 'workloads'; readonly context: string; readonly namespace: string; readonly names: readonly string[] }
  | {
      readonly type: 'grafana';
      readonly instance: string;
      readonly folders: readonly string[];
      readonly labels: Readonly<Record<string, string>>;
      readonly firing: 'down' | 'warning' | 'severity';
    }
  | {
      readonly type: 'loki';
      readonly instance: string;
      readonly source: string;
      readonly query: string;
      readonly minutes: number;
      readonly warning: number;
      readonly down: number;
      /** Added to the query in the link to Grafana only. */
      readonly format?: string;
      /** The labels Grafana shows as columns between the time and the line. Empty: no table. */
      readonly fields?: readonly string[];
    };

export interface Entry {
  readonly id: string;
  readonly name: string;
  readonly group: string;
  readonly paused: boolean;
  readonly interval?: number;
  readonly link: string;
  readonly log?: Log;
  readonly check: Check;
}

export interface Config {
  readonly version: number;
  readonly settings: Settings;
  readonly grafana: readonly Grafana[];
  readonly entries: readonly Entry[];
}

export interface ConfigView {
  readonly config: Config;
  readonly path: string;
  readonly problem: string | null;
  readonly autostart: boolean;
  /** Those that have one, such as `check:…` or `grafana:…`. The secrets themselves never get here. */
  readonly secrets: readonly string[];
}

export interface KubeContexts {
  readonly current: string | null;
  readonly contexts: ReadonlyArray<{ readonly name: string; readonly namespace: string }>;
}

/** Empty stands for the default. */
export interface KubeTools {
  readonly kubectl: string;
  readonly kubeconfig: string;
}

/**
 * The commands of the Rust backend in `src-tauri/src`, with their arguments and result. The stand-in in
 * `dev/mock-tauri.ts` serves the same table, so the compiler finds a command that one side lacks.
 */
export interface Backend {
  language: [void, Locale];
  status: [void, Status];
  /** Null stands for all. */
  check_now: [{ id: string | null }, void];
  mute: [{ until: number | null }, void];
  load_config: [void, ConfigView];
  reload_config: [void, void];
  /** `secrets` holds only those that were entered. */
  save_config: [{ config: Config; secrets: Readonly<Record<string, string>> }, void];
  set_autostart: [{ on: boolean }, void];
  try_entry: [{ entry: Entry; config: Config; secret: string | null }, Outcome];
  open_link: [{ id: string; detail: number | null }, void];
  open_log: [{ id: string; detail: number | null }, void];
  log_problem: [void, string | null];
  kube_contexts: [KubeTools, KubeContexts];
  kube_namespaces: [KubeTools & { context: string }, string[]];
  kube_workloads: [KubeTools & { context: string; namespace: string }, Detail[]];
  show_settings: [void, void];
  hide_popover: [void, void];
  resize_popover: [{ height: number }, void];
  updates: [void, Updates];
  allow_updates: [{ on: boolean }, void];
  check_updates: [void, void];
  /** Restarts the app if it works. */
  install_update: [void, void];
}

export type BackendCommand = keyof Backend;

export function call<K extends BackendCommand>(command: K, ...args: Backend[K][0] extends void ? [] : [Backend[K][0]]): Promise<Backend[K][1]> {
  return invoke<Backend[K][1]>(command, args[0] as Record<string, unknown> | undefined);
}

export interface Events {
  status: Status;
  config: null;
  /** Switched in the menu or the settings. */
  autostart: boolean;
  updates: Updates;
}

export async function on<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void): Promise<void> {
  await listen<Events[K]>(event, ({ payload }) => handler(payload));
}

/** All command names, checked against `generate_handler!` in `src-tauri/src/main.rs` by a test. */
export const BACKEND_COMMANDS = Object.keys({
  language: 1, status: 1, check_now: 1, mute: 1, load_config: 1, reload_config: 1, save_config: 1, set_autostart: 1,
  try_entry: 1, open_link: 1, open_log: 1, log_problem: 1, kube_contexts: 1, kube_namespaces: 1, kube_workloads: 1,
  show_settings: 1, hide_popover: 1, resize_popover: 1, updates: 1, allow_updates: 1, check_updates: 1, install_update: 1,
} satisfies Record<BackendCommand, 1>) as BackendCommand[];
