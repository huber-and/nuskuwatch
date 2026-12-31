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
import type { Config, Detail, EntryStatus, Outcome, State, Status } from '@nuskuwatch/ui/platform/backend';
import { emit } from '@tauri-apps/api/event';
import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import type { Backend, BackendCommand } from '../src/platform/backend';

/** What the names in this example are about. */
const symbols: Readonly<Record<string, string>> = {
  Portal: 'layout-dashboard', Anmeldung: 'key', Kundenverwaltung: 'users', Konsole: 'terminal-2', Werkstatt: 'car', Lager: 'packages', Etiketten: 'printer', Hilfe: 'lifebuoy', Berichte: 'chart-line',
  Zertifikat: 'certificate', MQTT: 'antenna', Alarme: 'bell', 'Alte Datenbank': 'database', Router: 'router', 'Gateway-Log': 'route', 'NATS-Log': 'arrows-exchange', 'Mail-Log': 'mail',
};

export function entry(name: string, group: string, state: State, message: string, latencyMs: number | null = null, details: Detail[] = []): EntryStatus {
  const outcome: Outcome = { state, message, latencyMs, at: null, details };
  return { id: `${group}/${name}`, name, group, symbol: symbols[name] ?? '', kind: name.includes('Log') ? 'loki' : 'http', state, since: Date.now() - 12 * 60_000, checked: Date.now(), checking: false, unconfirmed: false, outcome, link: null, hasLog: false };
}

const alert = (name: string, state: State): Detail => ({ name, state, message: 'ausgelöst', link: null, workload: null });
const web = ['Portal', 'Anmeldung', 'Kundenverwaltung', 'Konsole', 'Werkstatt', 'Lager', 'Etiketten', 'Hilfe', 'Berichte', 'Suche'];
const entries = [
  ...web.map((name, index) => entry(name, 'Prod', 'ok', 'HTTP 200', 38 + index * 7)),
  entry('Zertifikat', 'Prod', 'warning', 'Zertifikat noch 12 Tage gültig', 31),
  entry('MQTT', 'Prod', 'ok', 'Port offen', 24),
  entry('Alarme', 'Prod', 'down', '2 von 48 Regeln ausgelöst', null, [alert('Speicher fast voll', 'down'), alert('Warteschlange wächst', 'warning')]),
  ...['Fehler im Log', 'Gateway-Log', 'NATS-Log', 'APISIX-Log', 'Datenbank-Log', 'Mail-Log', 'Lager-Log', 'Import-Log'].map((name) => entry(name, 'Prod', 'ok', '0 Zeilen in 5 min')),
  ...['Portal', 'Anmeldung', 'MQTT', 'Fehler im Log', 'NATS-Log'].map((name) => entry(name, 'Test', 'ok', 'HTTP 200', 52)),
  entry('Alte Datenbank', 'Test', 'paused', ''),
  ...['Anmeldung', 'Konsole', 'MQTT'].map((name) => entry(name, 'Dev', 'ok', 'HTTP 200', 44)),
  entry('Router', '', 'ok', 'Port offen', 2),
];

export const mock = {
  language: 'de' as 'de' | 'en',
  /** What was called, with its arguments. */
  calls: [] as Array<[string, unknown]>,
  /** Set to make every change of the configuration fail. */
  refusal: undefined as string | undefined,
  status: { overall: 'down', mutedUntil: null, problem: null, entries } as Status,
  config: {
    version: 1,
    settings: { language: 'system', interval: 60, failures: 2, notifications: true, rotate: 20, updateCheck: 'off', kubectl: '/opt/kubectl', kubeconfig: '', nabuedit: '' },
    grafana: [], entries: [],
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
};

mockWindows('main');
mockIPC((command, args) => {
  if (command.startsWith('plugin:')) return undefined;
  mock.calls.push([command, args]);
  return (handlers as Record<string, (args: unknown) => unknown>)[command]!(args);
}, { shouldMockEvents: true });
if (typeof window !== 'undefined') Object.assign(window, { __mock: mock });
