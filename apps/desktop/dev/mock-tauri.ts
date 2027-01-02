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

// Stands in for the Tauri backend when a page runs in a plain browser (`npm run dev`) or in a test.
import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import type { Config, Detail, EntryStatus, Outcome, Status } from '@nuskuwatch/ui/platform/backend';
import { chartsOf } from '../../../packages/ui/dev/mock-charts';
import type { Backend, BackendCommand, Updates } from '../src/platform/backend';

const minutes = (count: number) => Date.now() - count * 60_000;
const outcome = (state: Outcome['state'], message: string, latencyMs: number | null = null, details: Detail[] = []): Outcome => ({ state, message, latencyMs, at: null, details });
const detail = (name: string, state: Detail['state'], message: string, more: Partial<Detail> = {}): Detail => ({ name, state, message, link: null, workload: null, ...more });
const entry = (id: string, group: string, kind: EntryStatus['kind'], result: Outcome | null, more: Partial<EntryStatus> = {}): EntryStatus => ({
  id, name: id, group, system: '', symbol: '', kind, state: result?.state ?? 'unknown', since: minutes(12), checked: minutes(0), checking: false,
  unconfirmed: false, outcome: result, link: null, hasLog: false, hasDashboard: false, confirmable: false, off: false, ...more,
});

export const mock = {
  language: 'de' as 'de' | 'en',
  logProblem: null as string | null,
  /** What was called, with its arguments. */
  calls: [] as Array<[string, unknown]>,
  /** Set to make every change of the configuration fail. */
  refusal: undefined as string | undefined,
  status: {
    overall: 'down',
    mutedUntil: null,
    board: true,
    line: { connected: true, problem: null },
    problem: null,
    entries: [
      entry('Portal', 'Test', 'http', outcome('ok', 'HTTP 200', 48), { link: 'https://test.example.com' }),
      entry('Zertifikat', 'Test', 'tls', outcome('warning', 'Noch 12 Tage gültig', 31)),
      entry('Portal Prod', 'Prod', 'http', outcome('ok', 'HTTP 200', 62), { link: 'https://example.com' }),
      entry('Shop', 'Prod', 'workloads', outcome('down', '1 von 3 Workloads bereit', null, [
        detail('api', 'ok', '2 von 2 bereit', { workload: 'deployment/api' }),
        detail('web', 'down', '0 von 2 bereit', { workload: 'deployment/web' }),
        detail('db', 'warning', '2 von 3 bereit', { workload: 'statefulset/db' }),
      ])),
      entry('Alarme', 'Prod', 'grafana', outcome('ok', '14 Regeln ruhig'), { link: 'https://grafana.example.com/alerting/list' }),
      entry('tpm-web', 'Prod', 'http', outcome('ok', 'HTTP 200', 71), { name: 'Erreichbar', system: 'TPM', symbol: 'building-factory', link: 'https://tpm.example.com', hasDashboard: true }),
      entry('tpm-log', 'Prod', 'loki', outcome('ok', '0 Zeilen in 5 min', 90), { name: 'Log', system: 'TPM' }),
      entry('login-web', 'Prod', 'http', outcome('ok', 'HTTP 200', 38), { name: 'Erreichbar', system: 'Keycloak', symbol: 'key' }),
      entry('login-tls', 'Prod', 'tls', outcome('warning', 'Noch 12 Tage gültig', 31), { name: 'Zertifikat', system: 'Keycloak' }),
      entry('login-log', 'Prod', 'loki', outcome('ok', '0 Zeilen in 5 min', 84), { name: 'Log', system: 'Keycloak' }),
      entry('Alte Datenbank', 'Prod', 'tcp', null, { state: 'paused' }),
    ],
  } as Status,
  config: {
    version: 1,
    settings: { language: 'system', interval: 60, failures: 2, notifications: true, rotate: 20, hold: 60, updateCheck: 'off', kubectl: '', kubeconfig: '', nabuedit: '', remote: true, computer: '' },
    grafana: [{ id: 'g', name: 'Grafana', url: 'https://grafana.example.com' }],
    entries: [
      { id: 'a', name: 'Portal', group: 'Test', paused: false, link: '', check: { type: 'http', url: 'https://test.example.com', head: false, status: '', contains: '', jsonPath: 'status', jsonValue: 'UP', slowMs: 0, auth: 'bearer', user: '' } },
      { id: 'b', name: 'Shop', group: 'Prod', symbol: 'shopping-cart', paused: false, link: '', check: { type: 'workloads', context: 'prod', namespace: 'shop', names: ['deployment/web'] } },
    ],
  } as Config,
  updates: { supported: true, ask: false, current: '0.1.0', version: null, step: null, percent: null } as Updates,
  /** What the check for updates finds. */
  newVersion: null as string | null,
  problem: null as string | null,
  secrets: ['grafana:g', 'check:a'],
  autostart: false,
  code: '7K2M-Q4RT-9XWB-03HE',
  async switchAutostart(on: boolean): Promise<void> {
    mock.autostart = on;
    await emit('autostart', on);
  },
  adopted: null as number | null,
  /** The other device has changed something. */
  async changeOutside(change: (config: Config) => Partial<Config>): Promise<void> {
    mock.config = structuredClone({ ...mock.config, ...change(mock.config) });
    await emit('config');
  },
  async show(status: Partial<Status>): Promise<void> {
    mock.status = { ...mock.status, ...status };
    await emit('status', mock.status);
  },
  shownDashboard: 'tpm-web' as string | null,
  async showDashboard(id: string): Promise<void> {
    mock.shownDashboard = id;
    await emit('dashboard');
  },
  async showUpdates(updates: Partial<Updates>): Promise<void> {
    mock.updates = { ...mock.updates, ...updates };
    await emit('updates', mock.updates);
  },
};

/** As in the real backend, the pages hear of it before the answer, and nobody shares an object with them. */
function store(config: Config): void {
  mock.config = structuredClone(config);
  void emit('config');
}

const handlers: { [K in BackendCommand]: (args: Backend[K][0]) => Backend[K][1] } = {
  language: () => mock.language,
  status: () => mock.status,
  check_now: () => undefined,
  confirm: () => undefined,
  mute: ({ until }) => void mock.show({ mutedUntil: until }),
  load_config: () => ({ config: structuredClone(mock.config), path: '~/Library/Application Support/io.github.huber-and.nuskuwatch/config.json', log: '~/Library/Logs/io.github.huber-and.nuskuwatch/nuskuwatch.log', version: '0.1.0', adopted: mock.adopted, problem: mock.problem, autostart: mock.autostart, secrets: mock.secrets }),
  reload_config: () => undefined,
  save_config: ({ config, secrets }) => {
    if (mock.refusal) throw mock.refusal;
    store(config);
    mock.secrets = [...mock.secrets, ...Object.keys(secrets)];
  },
  set_autostart: ({ on }) => void mock.switchAutostart(on),
  try_entry: () => outcome('ok', 'HTTP 200', 42),
  open_link: () => undefined,
  open_log: () => undefined,
  log_problem: () => mock.logProblem,
  kube_contexts: () => ({ current: 'test', contexts: [{ name: 'test', namespace: 'default' }, { name: 'prod', namespace: 'shop' }] }),
  kube_namespaces: () => ['default', 'shop'],
  kube_workloads: () => [detail('api', 'ok', '2/2', { workload: 'deployment/api' }), detail('db', 'ok', '3/3', { workload: 'statefulset/db' })],
  pairing: () => (mock.config.settings.remote ? { host: 'mac.local', code: mock.code } : null),
  renew_pairing: () => void (mock.code = 'NEW0-NEW0-NEW0-NEW0'),
  show_settings: () => undefined,
  show_dashboard: ({ id }) => void mock.showDashboard(id),
  shown_dashboard: () => mock.shownDashboard,
  dashboard: ({ span }) => chartsOf(span),
  hide_popover: () => undefined,
  resize_popover: () => undefined,
  updates: () => mock.updates,
  allow_updates: () => void mock.showUpdates({ ask: false }),
  check_updates: () => void mock.showUpdates({ version: mock.newVersion }),
  install_update: () => void mock.showUpdates({ step: 'downloading', percent: 42 }),
};

mockWindows('main');
mockIPC((command, args) => {
  if (command.startsWith('plugin:')) return undefined;
  mock.calls.push([command, args]);
  return (handlers as Record<string, (args: unknown) => unknown>)[command]!(args);
}, { shouldMockEvents: true });
if (typeof window !== 'undefined') Object.assign(window, { __mock: mock });
