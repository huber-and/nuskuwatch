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
  /** Only for the backend. */
  readonly certain?: boolean;
  readonly link?: string | null;
  readonly readTo?: number | null;
}

/** Times are milliseconds since 1970. */
export interface EntryStatus {
  readonly id: string;
  readonly name: string;
  readonly group: string;
  /** What several checks of a group are about, such as an application. Empty for a check of its own. */
  readonly system: string;
  /** Empty for that of the kind. */
  readonly symbol: string;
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
  /** Whether there are charts to show. */
  readonly hasDashboard: boolean;
  /** Something in a log that stays until the user has seen it. */
  readonly confirmable: boolean;
  /** Turned off on purpose, so that "ok" does not mean that it runs. */
  readonly off: boolean;
}

export interface Status {
  readonly overall: State;
  readonly entries: readonly EntryStatus[];
  readonly mutedUntil: number | null;
  /** Why there is no usable configuration. */
  readonly problem: string | null;
  /** Whether NuskuBoard does the checks. Null if it is not connected at all. */
  readonly board?: boolean | null;
  /** The line to the other device, and why it is broken if that is known. Null if none is set up. */
  readonly line?: { readonly connected: boolean; readonly problem: string | null } | null;
}

export interface Settings {
  language: string;
  interval: number;
  failures: number;
  notifications: boolean;
  /** Seconds until the dashboard shows the next group. 0: it stays. */
  rotate: number;
  /** Minutes for which something found in a log stays, though newer lines are fine. 0: until it is confirmed. */
  hold: number;
  updateCheck: 'ask' | 'on' | 'off';
  kubectl: string;
  kubeconfig: string;
  nabuedit: string;
  /** Whether NuskuBoard is connected to this computer. */
  remote: boolean;
  /** The computer that NuskuBoard is connected to. Empty: none. */
  computer: string;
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
      /** Turned off on purpose. Then an answer is what is wrong. */
      readonly off?: boolean;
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
      /** Names of rule groups. Without any: all. */
      readonly groups?: readonly string[];
      /** Names of rule groups to leave out, because another entry shows them. */
      readonly without?: readonly string[];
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
  readonly system?: string;
  /** Without it, that of the kind. */
  readonly symbol?: string;
  readonly paused: boolean;
  readonly interval?: number;
  readonly link: string;
  /** The address of a Grafana dashboard. Its charts give a closer look at the system. */
  readonly dashboard?: string;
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
  /** Where the log file is. */
  readonly log: string;
  /** Of the app. */
  readonly version: string;
  /** When the configuration of the other device was taken over for the last time since the start. */
  readonly adopted: number | null;
  readonly problem: string | null;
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

/** The commands both apps have, with their arguments and result. Each app adds its own. */
export interface SharedBackend {
  language: [void, Locale];
  status: [void, Status];
  /** Null stands for all. */
  check_now: [{ id: string | null }, void];
  /** The user has seen what a log said. Only newer lines count from here on. */
  confirm: [{ id: string }, void];
  load_config: [void, ConfigView];
  reload_config: [void, void];
  /** `secrets` holds only those that were entered. */
  save_config: [{ config: Config; secrets: Readonly<Record<string, string>> }, void];
  /** The charts behind an entry for the last `span` seconds. */
  dashboard: [{ id: string; span: number }, Charts];
  try_entry: [{ entry: Entry; config: Config; secret: string | null }, Outcome];
}

/** Only where kubectl can run. */
export interface KubeBackend {
  kube_contexts: [KubeTools, KubeContexts];
  kube_namespaces: [KubeTools & { context: string }, string[]];
  kube_workloads: [KubeTools & { context: string; namespace: string }, Detail[]];
}

export interface SharedEvents {
  status: Status;
  config: null;
}

export type Call<B> = <K extends keyof B & string>(
  command: K, ...args: B[K] extends [infer A, unknown] ? (A extends void ? [] : [A]) : never
) => Promise<B[K] extends [unknown, infer R] ? R : never>;

export type On<E> = <K extends keyof E & string>(event: K, handler: (payload: E[K]) => void) => Promise<void>;

/** The commands of an app, typed by its table. */
export function caller<B>(): Call<B> {
  return ((command: string, args?: Record<string, unknown>) => invoke(command, args)) as Call<B>;
}

export function listener<E>(): On<E> {
  return async (event, handler) => {
    await listen<E[typeof event]>(event, ({ payload }) => handler(payload));
  };
}

export const call = caller<SharedBackend & KubeBackend>();
export const on = listener<SharedEvents>();
