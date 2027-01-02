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

import { beforeEach, expect, test, vi } from 'vitest';

type Mock = typeof import('../dev/mock-tauri').mock;

/** Loads a page as its HTML file does, with the stand-in for the backend. */
async function open(page: 'dashboard' | 'settings', prepare: (mock: Mock) => void = () => undefined): Promise<Mock> {
  vi.resetModules();
  document.body.className = page;
  document.body.innerHTML = '<main id="content"></main>';
  const { mock } = await import('../dev/mock-tauri');
  prepare(mock);
  if (page === 'dashboard') await import('../src/dashboard/start');
  else await import('../src/settings/start');
  return mock;
}

const text = (selector = '#content') => document.querySelector(selector)?.textContent ?? '';
const names = (selector: string) => [...document.querySelectorAll(`${selector} .name`)].map((it) => it.textContent);
const button = (name: string) => [...document.querySelectorAll('button')].find((it) => it.textContent === name)!;
const online = (value: boolean) => vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(value);

beforeEach(() => void online(true));

test('problems become cards, the worst first, and everything else tiles', async () => {
  const mock = await open('dashboard');
  expect(text('h1')).toBe('3 von 25 auffällig');
  expect(names('.cards .line')).toEqual(['Alarme', 'Anmeldung', 'Gateway']);
  expect(names('.cards li')).toEqual(['Speicher fast voll', 'Warteschlange wächst', 'Erreichbar', 'Log', 'Timeout beim Lesen der Datenbank']);
  expect(text('.cards .warning .message')).toMatch(/^Zertifikat · Noch 12 Tage gültig/);
  // Those of the first group, without the two above.
  expect(document.querySelectorAll('.tiles article')).toHaveLength(6);
  expect(text('.tiles article')).toBe('KonsoleErreichbar59 msLog0 Zeilen in 5 min');
  expect(mock.calls).toContainEqual(['keep_awake', { on: true }]);
  await mock.show({ overall: 'ok', entries: mock.status.entries.filter((it) => it.state === 'ok') });
  expect(text('h1')).toBe('Alles in Ordnung');
  expect(document.querySelector('.cards')).toBeNull();
});

const current = () => text('.groups [aria-current]');

test('the groups take turns, in the order of the settings', async () => {
  const mock = await open('dashboard');
  expect([...document.querySelectorAll('.groups .lamp')].map((it) => it.parentElement!.textContent)).toEqual(['Prod', 'Test', 'Dev', 'Weitere']);
  expect(current()).toBe('Prod');
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    button('Test').click();
    expect(current()).toBe('Test');
    // Chosen by hand it stays longer.
    vi.advanceTimersByTime(59_000);
    expect(current()).toBe('Test');
    vi.advanceTimersByTime(1000);
    expect(current()).toBe('Dev');
    vi.advanceTimersByTime(40_000);
    expect(current()).toBe('Prod');
    // The problems stay, whatever group is shown.
    vi.advanceTimersByTime(20_000);
    expect(current()).toBe('Test');
    expect(names('.cards .line')).toEqual(['Alarme', 'Anmeldung', 'Gateway']);
    button('⏸').click();
    vi.advanceTimersByTime(600_000);
    expect(current()).toBe('Test');
    button('▶').click();
    vi.advanceTimersByTime(20_000);
    expect(current()).toBe('Dev');
  } finally {
    vi.useRealTimers();
  }
  // A group that is gone leaves the first one.
  await mock.show({ entries: mock.status.entries.filter((it) => it.group !== 'Dev') });
  expect(current()).toBe('Prod');
  await mock.show({ entries: mock.status.entries.filter((it) => it.group === 'Prod') });
  expect(document.querySelector('.groups')).toBeNull();
});

test('what a log said stays until it is confirmed', async () => {
  const mock = await open('dashboard');
  button('Gesehen').click();
  await vi.waitFor(() => expect(mock.calls).toContainEqual(['confirm', { id: 'Prod/Gateway/Log' }]));
});

test('a lost connection is one message and leaves what was known', async () => {
  const mock = await open('dashboard');
  online(false);
  window.dispatchEvent(new Event('offline'));
  expect(text('h1')).toBe('Keine Verbindung');
  await mock.show({ overall: 'unknown', entries: mock.status.entries.map((it) => ({ ...it, state: 'unknown' })) });
  expect(document.body.classList.contains('lost')).toBe(true);
  expect(document.querySelector('.cards')).toBeNull();
  expect(document.querySelectorAll('.tiles .ok.symbol')).toHaveLength(17);
  online(true);
  await mock.show({ entries: mock.status.entries.map((it) => ({ ...it, state: 'ok' })) });
  expect(document.body.classList.contains('lost')).toBe(false);
});

test('when no server at all answers, it is the connection', async () => {
  const mock = await open('dashboard');
  await mock.show({ entries: mock.status.entries.map((it) => ({ ...it, state: it.state === 'paused' || it.off ? it.state : 'down' })) });
  expect(text('h1')).toBe('Keine Verbindung');
  // One or two alone can really be down.
  await mock.show({ entries: mock.status.entries.slice(0, 2) });
  expect(text('h1')).toBe('2 von 2 auffällig');
});

test('nothing is a problem before the first look', async () => {
  await open('dashboard', (mock) => {
    mock.status = { ...mock.status, overall: 'unknown', entries: mock.status.entries.map((it) => ({ ...it, state: 'unknown', checked: null, outcome: null })) };
  });
  expect(text('h1')).toBe('Wird geprüft …');
  expect(document.querySelector('.cards')).toBeNull();
});

test('an empty dashboard says what to do, in English too', async () => {
  await open('dashboard', (mock) => {
    mock.language = 'en';
    mock.status = { ...mock.status, entries: [] };
  });
  expect(text()).toContain('load the configuration of NuskuWatch');
});

test('the settings load a configuration and name the missing token', async () => {
  const mock = await open('settings');
  const config = { ...mock.config, grafana: [{ id: 'g', name: 'Monitor', url: 'https://g.example.com' }] };
  button('Konfiguration laden').click();
  const input = document.querySelector<HTMLInputElement>('input[type="file"]')!;
  Object.defineProperty(input, 'files', { value: [{ text: async () => JSON.stringify(config) }] });
  input.dispatchEvent(new Event('change'));
  await vi.waitFor(() => expect(text('.import-result')).toContain('Monitor'));
  expect(mock.config.grafana).toHaveLength(1);
});

test('the settings offer only what an iPad can check, and keep what it does not know', async () => {
  const mock = await open('settings');
  expect([...document.querySelector('select')!.options].map((it) => it.value)).toEqual(['http', 'tcp', 'tls', 'ping', 'grafana', 'loki']);
  button('Allgemein').click();
  document.querySelector<HTMLInputElement>('[name="interval"]')!.value = '120';
  document.querySelector<HTMLInputElement>('[name="rotate"]')!.value = '';
  button('Sichern').click();
  await vi.waitFor(() => expect(mock.config.settings.interval).toBe(120));
  expect(mock.config.settings.rotate).toBe(0);
  expect(mock.config.settings.kubectl).toBe('/opt/kubectl');
});

test('a tap on a system shows its charts, and the way back', async () => {
  const mock = await open('dashboard');
  const label = 'Diagramme von „MQTT“ zeigen';
  const system = () => document.querySelector<HTMLElement>(`[aria-label="${label}"]`)!.closest('article')!;
  system().click();
  await vi.waitFor(() => expect(document.querySelectorAll('figure')).toHaveLength(11));
  expect(mock.calls).toContainEqual(['dashboard', { id: 'Prod/MQTT/Port', span: 3600 }]);
  expect(text('.closer h2')).toBe('Prod › MQTT');
  expect(text('.closer .bar p')).toContain('nicht darstellbar: Ohne Abholer');
  // The problems elsewhere stay in sight, and a new status does not close it.
  await mock.show({});
  expect(text('h1')).toBe('3 von 25 auffällig');
  expect(document.querySelectorAll('figure')).toHaveLength(11);
  expect(text('.stat .down strong')).toBe('3');
  expect(text('figure .error')).toContain('parse error');
  document.querySelector<HTMLElement>('[aria-label="Alles jetzt prüfen"]')!.click();
  await vi.waitFor(() => expect(mock.calls.filter(([name]) => name === 'dashboard')).toHaveLength(2));
  expect(text('.closer output')).toBe('1 h');
  button('+').click();
  expect(text('.closer output')).toBe('3 h');
  await vi.waitFor(() => expect(mock.calls).toContainEqual(['dashboard', { id: 'Prod/MQTT/Port', span: 10_800 }]));
  for (let index = 0; index < 3; index++) button('−').click();
  expect(text('.closer output')).toBe('15 min');
  expect(button('−').disabled).toBe(true);
  button('‹ Übersicht').click();
  expect(document.querySelector('.closer')).toBeNull();
  expect(system()).toBeTruthy();
});

test('charts that cannot be had say why', async () => {
  const mock = await open('dashboard', (it) => (it.charts = 'Grafana: HTTP 403'));
  document.querySelector<HTMLElement>('.tiles .charts')!.click();
  await vi.waitFor(() => expect(text('.closer .error')).toBe('Grafana: HTTP 403'));
  expect(mock.status.entries.length).toBeGreaterThan(0);
});

test('the charts are asked for again as often as the dashboard says', async () => {
  const mock = await open('dashboard');
  const asked = () => mock.calls.filter(([name]) => name === 'dashboard').length;
  vi.useFakeTimers();
  try {
    document.querySelector<HTMLElement>('.tiles .charts')!.click();
    await vi.advanceTimersByTimeAsync(29_000);
    expect(asked()).toBe(1);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(asked()).toBe(2);
    // Nobody touches it, so the overview comes back and nothing is asked for any more.
    await vi.advanceTimersByTimeAsync(180_000);
    expect(document.querySelector('.closer')).toBeNull();
    const last = asked();
    await vi.advanceTimersByTimeAsync(120_000);
    expect(asked()).toBe(last);
  } finally {
    vi.useRealTimers();
  }
});

test('a dashboard shows its log, and what is unfolded stays so', async () => {
  await open('dashboard');
  document.querySelector<HTMLElement>('.tiles .charts')!.click();
  await vi.waitFor(() => expect(document.querySelectorAll('.rows li')).toHaveLength(3));
  expect(document.querySelectorAll('.rows .lamp')).toHaveLength(3);
  expect(text('.log .at')).toBe('Nur die neuesten 3 Zeilen');
  const details = () => document.querySelector('details')!;
  expect(details().querySelector('pre')!.textContent).toContain('Queue.java:87');
  details().open = true;
  details().dispatchEvent(new Event('toggle'));
  const before = details();
  document.querySelector<HTMLElement>('[aria-label="Alles jetzt prüfen"]')!.click();
  await vi.waitFor(() => expect(details()).not.toBe(before));
  expect(details().open).toBe(true);
});

test('pages open on the computer, if there is one', async () => {
  const mock = await open('dashboard', (it) => {
    it.config.settings.computer = '';
  });
  expect(document.querySelector('.elsewhere')).toBeNull();
  const [first] = mock.status.entries.filter((it) => it.state === 'down');
  const again = await open('dashboard', (it) => {
    it.config.settings.computer = 'mac.local';
    it.status = { ...it.status, entries: [{ ...first!, link: 'https://grafana.example.com' }] };
  });
  const pages = () => again.calls.filter(([command]) => command === 'open_on_computer').map(([, args]) => args);
  document.querySelector<HTMLButtonElement>('.cards .elsewhere')!.click();
  await vi.waitFor(() => expect(text('.toast')).toBe('Am Computer geöffnet'));
  expect(pages()).toEqual([{ request: { open: 'link', id: first!.id } }]);
  again.refusal = 'mac.local antwortet nicht';
  document.querySelector<HTMLButtonElement>('.cards .elsewhere')!.click();
  await vi.waitFor(() => expect(text('.toast')).toBe('mac.local antwortet nicht'));
  again.refusal = undefined;

  await again.show({ entries: [{ ...first!, hasDashboard: true }] });
  document.querySelector<HTMLButtonElement>('button.name')!.click();
  document.querySelector<HTMLButtonElement>('.closer .elsewhere')!.click();
  expect(pages().at(-1)).toEqual({ request: { open: 'dashboard', id: first!.id, span: 3600 } });
});

test('the header shows the line to NuskuWatch and says what is wrong', async () => {
  const mock = await open('dashboard', (it) => (it.status = { ...it.status, line: null }));
  const node = () => document.querySelector<HTMLButtonElement>('header .connection');
  expect(node()).toBeNull();
  await mock.show({ line: { connected: true, problem: null } });
  expect(node()!.classList).toContain('connected');
  await mock.show({ line: { connected: false, problem: 'Der Code stimmt nicht' } });
  node()!.click();
  expect(text('.toast')).toContain('Der Code stimmt nicht');
});
