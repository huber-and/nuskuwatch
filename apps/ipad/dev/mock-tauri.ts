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
import type { Charts, Config, Detail, EntryStatus, Kind, Outcome, State, Status } from '@nuskuwatch/ui/platform/backend';
import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { charts, chartsOf } from '../../../packages/ui/dev/mock-charts';
import type { Backend, BackendCommand } from '../src/platform/backend';

/** What the names in this example are about. */
const symbols: Readonly<Record<string, string>> = {
  Anmeldung: 'key', Kundenverwaltung: 'users', Konsole: 'terminal-2', Werkstatt: 'car', Hilfe: 'lifebuoy', Berichte: 'chart-line',
  MQTT: 'antenna', Alarme: 'bell', 'Alte Datenbank': 'database', Router: 'router', Gateway: 'route',
};

export function entry(name: string, group: string, state: State, message: string, latencyMs: number | null = null, details: Detail[] = []): EntryStatus {
  const outcome: Outcome = { state, message, latencyMs, at: null, details };
  return { id: `${group}/${name}`, name, group, system: '', symbol: symbols[name] ?? '', kind: name === 'Alarme' ? 'grafana' : 'http', state, since: Date.now() - 12 * 60_000, checked: Date.now(), checking: false, unconfirmed: false, outcome, link: null, hasLog: false, hasDashboard: false, confirmable: false, off: false };
}

const alert = (name: string, state: State): Detail => ({ name, state, message: 'ausgelöst', link: null, workload: null });

/** A system with its checks. */
function system(name: string, group: string, checks: ReadonlyArray<readonly [name: string, kind: Kind, state: State, message: string, latencyMs?: number]>): EntryStatus[] {
  return checks.map(([check, kind, state, message, latencyMs = null]) => ({ ...entry(check, group, state, message, latencyMs), id: `${group}/${name}/${check}`, system: name, symbol: symbols[name] ?? '', kind }));
}

const web = (latencyMs: number) => ['Erreichbar', 'http', 'ok', 'HTTP 200', latencyMs] as const;
const log = ['Log', 'loki', 'ok', '0 Zeilen in 5 min'] as const;
const entries = [
  ...system('Anmeldung', 'Prod', [web(45), ['Zertifikat', 'tls', 'warning', 'Noch 12 Tage gültig', 31], log]),
  ...system('Konsole', 'Prod', [web(59), log]),
  ...system('Werkstatt', 'Prod', [web(66), log, ['Gateway-Log', 'loki', 'ok', '0 Zeilen in 5 min']]),
  ...system('Berichte', 'Prod', [web(94), ['Zertifikat', 'tls', 'ok', 'Noch 62 Tage gültig', 30]]),
  ...system('MQTT', 'Prod', [['Port', 'tcp', 'ok', 'Port offen', 24], log]).map((it) => ({ ...it, hasDashboard: it.name === 'Port' })),
  ...system('Gateway', 'Prod', [['Log', 'loki', 'warning', '7 Zeilen in 5 min']]).map((it) => ({ ...it, confirmable: true, outcome: { ...it.outcome!, at: Date.now() - 20 * 60_000, details: [alert('Timeout beim Lesen der Datenbank', 'warning')] } })),
  entry('Alarme', 'Prod', 'down', '2 von 48 Regeln ausgelöst', null, [alert('Speicher fast voll', 'down'), alert('Warteschlange wächst', 'warning')]),
  entry('Kundenverwaltung', 'Prod', 'ok', 'HTTP 200', 52),
  entry('Hilfe', 'Prod', 'ok', 'HTTP 200', 87),
  ...system('Konsole', 'Test', [web(52), log]),
  ...system('MQTT', 'Test', [['Port', 'tcp', 'ok', 'Port offen', 21], log]),
  entry('Alte Datenbank', 'Test', 'paused', ''),
  ...system('Anmeldung', 'Dev', [web(44), log]),
  { ...entry('Portal', 'Dev', 'ok', 'Abgeschaltet (HTTP 503)'), symbol: 'layout-dashboard', off: true },
  entry('Router', '', 'ok', 'Port offen', 2),
];

export const mock = {
  /** What a dashboard answers. A text is a refusal. */
  charts: charts as Charts | string,
  language: 'de' as 'de' | 'en',
  /** What was called, with its arguments. */
  calls: [] as Array<[string, unknown]>,
  /** Set to make every change of the configuration fail. */
  refusal: undefined as string | undefined,
  status: { overall: 'down', mutedUntil: null, problem: null, line: { connected: true, problem: null }, entries } as Status,
  config: {
    version: 1,
    settings: { language: 'system', interval: 60, failures: 2, notifications: true, rotate: 20, hold: 60, updateCheck: 'off', kubectl: '/opt/kubectl', kubeconfig: '', nabuedit: '', remote: false, computer: 'mac.local' },
    grafana: [],
    entries: [
      { id: 'a', name: 'Erreichbar', group: 'Prod', system: 'Anmeldung', symbol: 'key', paused: false, link: '', check: { type: 'tcp', host: 'login.example.com', port: 443 } },
      { id: 'b', name: 'Zertifikat', group: 'Prod', system: 'Anmeldung', paused: false, link: '', check: { type: 'tls', host: 'login.example.com', port: 443, warnDays: 21 } },
      { id: 'c', name: 'MQTT', group: 'Prod', symbol: 'antenna', paused: false, link: '', check: { type: 'tcp', host: 'mqtt.example.com', port: 8883 } },
      { id: 'd', name: 'Konsole', group: 'Test', symbol: 'terminal-2', paused: true, link: '', check: { type: 'tcp', host: 'test.example.com', port: 443 } },
    ],
  } as Config,
  problem: null as string | null,
  secrets: [] as string[],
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
  load_config: () => ({ config: structuredClone(mock.config), path: 'config.json', log: 'nuskuboard.log', version: '0.1.0', adopted: mock.adopted, problem: mock.problem, secrets: mock.secrets }),
  reload_config: () => undefined,
  save_config: ({ config, secrets }) => {
    if (mock.refusal) throw mock.refusal;
    store(config);
    mock.secrets = [...mock.secrets, ...Object.keys(secrets)];
  },
  import_config: ({ text }) => {
    store(JSON.parse(text) as Config);
  },
  try_entry: () => mock.status.entries[0]!.outcome!,
  keep_awake: () => undefined,
  open_on_computer: () => {
    if (mock.refusal) throw mock.refusal;
  },
  dashboard: ({ span }) => {
    if (typeof mock.charts === 'string') throw mock.charts;
    return chartsOf(span, mock.charts);
  },
};

mockWindows('main');
mockIPC((command, args) => {
  if (command.startsWith('plugin:')) return undefined;
  mock.calls.push([command, args]);
  return (handlers as Record<string, (args: unknown) => unknown>)[command]!(args);
}, { shouldMockEvents: true });
if (typeof window !== 'undefined') Object.assign(window, { __mock: mock });
