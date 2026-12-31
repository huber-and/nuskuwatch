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
import type { Config, Detail, EntryStatus, Kind, Outcome, State, Status } from '@nuskuwatch/ui/platform/backend';
import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import type { Backend, BackendCommand, Charts, Panel } from '../src/platform/backend';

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

/** Something that goes up and down, the same every time. */
function wave(name: string, height: number, phase: number, gap = false): Panel['series'][number] {
  const now = Math.floor(Date.now() / 1000);
  const points = Array.from({ length: 200 }, (_, index) => [now - (199 - index) * 108, height * (1 + 0.6 * Math.sin(index / 17 + phase) + 0.2 * Math.sin(index / 3 + phase))] as const);
  return { name, points: gap ? points.filter((_, index) => index < 90 || index > 110) : points };
}

function chart(title: string, kind: Panel['kind'], width: number, unit: string, series: Panel['series'], more: Partial<Panel> = {}): Panel {
  return { title, kind, width, unit, decimals: null, min: kind === 'lines' ? 0 : null, max: null, calc: 'lastNotNull', steps: [{ value: null, color: 'green' }], step: 108, series, rows: [], more: 0, error: null, ...more };
}

const line = (minutes: number, level: string, message: string, detail = '') => ({ time: Date.now() - minutes * 60_000, level, service: 'shop', message, detail });
const rows = [
  line(2, 'WARN', 'Invalid data format: [W]'),
  line(9, 'ERROR', 'Reading the queue failed', 'java.net.SocketTimeoutException: Read timed out\n\tat com.example.shop.Queue.read(Queue.java:87)\n\tat com.example.shop.Worker.run(Worker.java:31)'),
  line(31, 'WARN', 'A consumer is slow, and this message is so long that it does not fit into a single line of the table on the screen of an iPad of the sixth generation'),
];

const names = ['orders', 'billing', 'telemetry-ingest', 'notifications', 'audit', 'search-index', 'reports', 'a-consumer-with-a-really-long-name-that-does-not-fit'];

export const charts: Charts = {
  title: 'Nachrichten', from: Math.floor(Date.now() / 1000) - 21_600, to: Math.floor(Date.now() / 1000), refresh: 30, skipped: ['Ohne Abholer'],
  panels: [
    chart('Speicher belegt', 'stat', 4, 'percentunit', [wave('', 0.7, 0)], { steps: [{ value: null, color: 'green' }, { value: 0.5, color: 'orange' }, { value: 0.95, color: 'red' }] }),
    chart('Streams', 'stat', 4, 'short', [{ name: '', points: [[0, 14]] }]),
    chart('Verbindungen', 'stat', 4, 'short', [{ name: '', points: [[0, 12_345]] }]),
    chart('Fehler', 'stat', 4, 'short', [{ name: '', points: [[0, 3]] }], { steps: [{ value: null, color: 'green' }, { value: 1, color: 'red' }] }),
    chart('Größe je Knoten', 'stat', 8, 'bytes', [wave('knoten-1', 3e9, 0), wave('knoten-2', 2e9, 1)]),
    chart('Rückstand je Abholer', 'lines', 12, 'short', names.map((name, index) => wave(name, 900 / (index + 1), index, index === 1)), { more: 2 }),
    chart('Nachrichten je Stream', 'lines', 12, 'cps', names.slice(0, 3).map((name, index) => wave(name, 4 / (index + 1), index * 2))),
    chart('Arbeitsspeicher', 'lines', 8, 'bytes', [wave('knoten-1', 9e7, 1)]),
    chart('Prozessor', 'lines', 8, 'percent', [wave('knoten-1', 12, 2)], { error: 'Grafana: HTTP 400 parse error', series: [] }),
    chart('Schnittstellenfehler', 'lines', 8, 'cps', [{ name: 'knoten-1', points: Array.from({ length: 200 }, (_, index) => [Math.floor(Date.now() / 1000) - (199 - index) * 108, 0] as const) }]),
    chart('Logging', 'log', 24, '', [], { rows, more: 1 }),
  ],
};

export const mock = {
  /** What a dashboard answers. A text is a refusal. */
  charts: charts as Charts | string,
  language: 'de' as 'de' | 'en',
  /** What was called, with its arguments. */
  calls: [] as Array<[string, unknown]>,
  /** Set to make every change of the configuration fail. */
  refusal: undefined as string | undefined,
  status: { overall: 'down', mutedUntil: null, problem: null, entries } as Status,
  config: {
    version: 1,
    settings: { language: 'system', interval: 60, failures: 2, notifications: true, rotate: 20, hold: 60, updateCheck: 'off', kubectl: '/opt/kubectl', kubeconfig: '', nabuedit: '' },
    grafana: [],
    entries: [
      { id: 'a', name: 'Erreichbar', group: 'Prod', system: 'Anmeldung', symbol: 'key', paused: false, link: '', check: { type: 'tcp', host: 'login.example.com', port: 443 } },
      { id: 'b', name: 'Zertifikat', group: 'Prod', system: 'Anmeldung', paused: false, link: '', check: { type: 'tls', host: 'login.example.com', port: 443, warnDays: 21 } },
      { id: 'c', name: 'MQTT', group: 'Prod', symbol: 'antenna', paused: false, link: '', check: { type: 'tcp', host: 'mqtt.example.com', port: 8883 } },
      { id: 'd', name: 'Konsole', group: 'Test', symbol: 'terminal-2', paused: true, link: '', check: { type: 'tcp', host: 'test.example.com', port: 443 } },
    ],
  } as Config,
  secrets: [] as string[],
  async show(status: Partial<Status>): Promise<void> {
    mock.status = { ...mock.status, ...status };
    await emit('status', mock.status);
  },
};

const handlers: { [K in BackendCommand]: (args: Backend[K][0]) => Backend[K][1] } = {
  language: () => mock.language,
  status: () => mock.status,
  check_now: () => undefined,
  confirm: () => undefined,
  load_config: () => ({ config: mock.config, path: 'config.json', problem: null, secrets: mock.secrets }),
  reload_config: () => undefined,
  save_config: ({ config }) => {
    if (mock.refusal) throw mock.refusal;
    mock.config = config;
  },
  import_config: ({ text }) => {
    mock.config = JSON.parse(text) as Config;
  },
  try_entry: () => mock.status.entries[0]!.outcome!,
  keep_awake: () => undefined,
  dashboard: ({ span }) => {
    if (typeof mock.charts === 'string') throw mock.charts;
    // Not more than there is.
    const { to, panels } = mock.charts;
    const cut = panels.map((it) => (it.kind === 'stat' ? it : { ...it, series: it.series.map((line) => ({ ...line, points: line.points.filter(([time]) => time >= to - span) })) }));
    return { ...mock.charts, from: to - span, panels: cut };
  },
};

mockWindows('main');
mockIPC((command, args) => {
  if (command.startsWith('plugin:')) return undefined;
  mock.calls.push([command, args]);
  return (handlers as Record<string, (args: unknown) => unknown>)[command]!(args);
}, { shouldMockEvents: true });
if (typeof window !== 'undefined') Object.assign(window, { __mock: mock });
