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
async function open(page: 'popover' | 'settings' | 'dashboard', prepare: (mock: Mock) => void = () => undefined): Promise<Mock> {
  vi.resetModules();
  document.body.className = page;
  document.body.innerHTML = '<main id="content"></main>';
  const { mock } = await import('../dev/mock-tauri');
  prepare(mock);
  if (page === 'popover') await import('../src/popover/start');
  else if (page === 'dashboard') await import('../src/dashboard/start');
  else await import('../src/settings/start');
  return mock;
}

const text = () => document.getElementById('content')!.textContent!;
const button = (name: string, within: ParentNode = document) =>
  [...within.querySelectorAll('button')].find((it) => it.textContent === name || it.title === name)!;
const called = (mock: Mock, command: string) => mock.calls.filter(([name]) => name === command).map(([, args]) => args);
const field = (name: string) => document.querySelector<HTMLInputElement>(`dialog [name="${name}"]`)!;

beforeEach(() => {
  // jsdom has no modal dialogs.
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function (value?: string) {
    if (value !== undefined) this.returnValue = value;
    this.open = false;
    this.dispatchEvent(new Event('close'));
  };
});

test('the popover lists problems first and opens links and logs', async () => {
  const mock = await open('popover');
  const names = [...document.querySelectorAll('.line .name')].map((it) => it.textContent);
  expect(names).toEqual(['Shop', 'Keycloak', 'Erreichbar', 'Zertifikat', 'Log', 'Portal Prod', 'Alarme', 'TPM', 'Alte Datenbank', 'Zertifikat', 'Portal']);
  expect(text()).toContain('3 von 11 auffällig');
  button('Portal').click();
  expect(called(mock, 'open_link')).toEqual([{ id: 'Portal', detail: null }]);
  // The list is sorted, the index is not.
  const db = [...document.querySelectorAll('li')].find((it) => it.textContent!.includes('db'))!;
  button('Log', db).click();
  expect(called(mock, 'open_log')).toEqual([{ id: 'Shop', detail: 2, zone: -new Date().getTimezoneOffset() }]);
});

test('a system opens on a click and is checked as a whole', async () => {
  const mock = await open('popover');
  const tpm = () => document.querySelector<HTMLElement>('[data-id="system:Prod/TPM"]')!;
  expect(tpm().querySelector('.message')!.textContent).toBe('Erreichbar · Log');
  button('TPM').click();
  await vi.waitFor(() => expect(tpm().querySelectorAll('.checks article')).toHaveLength(2));
  tpm().querySelector<HTMLButtonElement>('[aria-label="Jetzt prüfen"]')!.click();
  await vi.waitFor(() => expect(called(mock, 'check_now')).toEqual([{ id: 'tpm-web' }, { id: 'tpm-log' }]));
  button('TPM').click();
  await vi.waitFor(() => expect(tpm().querySelector('.checks')).toBeNull());
});

test('a system with a dashboard opens its charts', async () => {
  const mock = await open('popover');
  const charts = document.querySelectorAll<HTMLElement>('[aria-label="Diagramme zeigen"]');
  expect(charts).toHaveLength(1);
  charts[0]!.click();
  expect(called(mock, 'show_dashboard')).toEqual([{ id: 'tpm-web' }]);
});

test('the window with the charts follows what is chosen', async () => {
  const mock = await open('dashboard');
  await vi.waitFor(() => expect(document.querySelectorAll('figure')).toHaveLength(11));
  const title = () => document.querySelector('h2')?.textContent;
  expect(title()).toBe('Prod › TPM');
  // There is no overview to go back to.
  expect(button('‹ Übersicht')).toBeUndefined();
  expect(called(mock, 'dashboard')).toEqual([{ id: 'tpm-web', span: 3600 }]);
  await mock.showDashboard('Shop');
  await vi.waitFor(() => expect(title()).toBe('Prod › Shop'));
  await mock.showDashboard('gone');
  await vi.waitFor(() => expect(text()).toBe('Diesen Eintrag gibt es nicht mehr.'));
});

test('a window with charts that nobody sees asks for nothing', async () => {
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  const mock = await open('dashboard');
  expect(called(mock, 'dashboard')).toHaveLength(0);
  hidden.mockRestore();
  document.dispatchEvent(new Event('visibilitychange'));
  expect(called(mock, 'dashboard')).toHaveLength(1);
});

test('what a log said can be confirmed', async () => {
  const mock = await open('popover', (it) => {
    it.status = { ...it.status, entries: it.status.entries.map((entry) => entry.id === 'login-log' ? { ...entry, state: 'warning', confirmable: true } : entry) };
  });
  button('✓').click();
  await vi.waitFor(() => expect(called(mock, 'confirm')).toEqual([{ id: 'login-log' }]));
});

test('the popover follows the status and says why there is no log', async () => {
  const mock = await open('popover', (it) => (it.logProblem = 'NabuEdit not found'));
  await vi.waitFor(() => expect(button('Log').disabled).toBe(true));
  expect(button('Log').title).toBe('NabuEdit not found');
  const [first] = mock.status.entries;
  await mock.show({ entries: [{ ...first!, outcome: { ...first!.outcome!, message: '7 Zeilen', at: new Date(2026, 0, 1, 3, 15).getTime() } }] });
  expect(text()).toContain('7 Zeilen um 03:15');
  await mock.show({ entries: [], overall: 'paused' });
  expect(text()).toContain('Noch nichts zu überwachen');
  await mock.show({ problem: 'line 3' });
  expect(text()).toContain('line 3');
});

test('the pages speak English', async () => {
  await open('popover', (it) => (it.language = 'en'));
  expect(text()).toContain('3 of 11 need attention');
});

test('a log check starts with a limit, and an empty limit means never', async () => {
  const mock = await open('settings');
  const kind = document.querySelector('select')!;
  kind.value = 'loki';
  button('Hinzufügen …').click();
  await vi.waitFor(() => expect(field('query')).not.toBeNull());
  field('name').value = 'Fehler';
  field('query').value = '{app="shop"} |= "ERROR"';
  field('format').value = ' | logfmt ';
  field('fields').value = 'service_name, pod,';
  button('Sichern', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(document.querySelector('dialog')).toBeNull());
  expect(mock.config.entries.at(-1)).toMatchObject({
    name: 'Fehler', interval: 300,
    check: { type: 'loki', instance: 'g', source: '', query: '{app="shop"} |= "ERROR"', minutes: 5, warning: 1, down: 0, format: '| logfmt', fields: ['service_name', 'pod'] },
  });
});

test('an entry keeps its fields, and the dialog stays open when saving fails', async () => {
  const mock = await open('settings', (it) => (it.refusal = 'no space'));
  const before = structuredClone(mock.config.entries[0]);
  button('Bearbeiten …').click();
  expect(field('jsonValue').value).toBe('UP');
  expect(field('secret').placeholder).toBe('unverändert');
  button('Sichern', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(document.querySelector('dialog .error')!.textContent).toBe('no space'));
  mock.refusal = undefined;
  field('secret').value = 'new';
  button('Sichern', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(document.querySelector('dialog')).toBeNull());
  expect(mock.config.entries[0]).toEqual(before);
  expect(called(mock, 'save_config').at(-1)).toMatchObject({ secrets: { 'check:a': 'new' } });
});

test('a new entry can be tried before it is stored', async () => {
  const mock = await open('settings');
  document.querySelector<HTMLSelectElement>('.bar select')!.value = 'grafana';
  button('Hinzufügen …').click();
  await vi.waitFor(() => expect(field('name')).toBeTruthy());
  field('name').value = 'Alarme';
  field('labels').value = 'team=a';
  field('groups').value = 'nats\n';
  button('Testen').click();
  await vi.waitFor(() => expect(document.querySelector('.outcome')!.textContent).toContain('HTTP 200 (42 ms)'));
  const [trial] = called(mock, 'try_entry') as Array<{ entry: unknown }>;
  expect(trial!.entry).toMatchObject({ name: 'Alarme', group: 'Prod', check: { type: 'grafana', instance: 'g', groups: ['nats'], without: [], labels: { team: 'a' } } });
  expect(called(mock, 'save_config')).toEqual([]);
});

test('workloads are chosen from the cluster', async () => {
  const mock = await open('settings');
  button('Bearbeiten …', document.querySelectorAll('.items li')[1]!).click();
  button('Workloads auswählen …').click();
  await vi.waitFor(() => expect(document.querySelectorAll('.choices input')).toHaveLength(3));
  document.querySelector<HTMLInputElement>('.choices input')!.click();
  button('Sichern', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(document.querySelector('dialog')).toBeNull());
  expect(mock.config.entries[1]!.check).toMatchObject({ names: ['deployment/web', 'deployment/api'] });
});

test('groups and systems are managed as a whole', async () => {
  const mock = await open('settings', (it) => {
    const [portal, shop] = it.config.entries;
    it.config = { ...it.config, entries: [portal!, { ...shop!, system: 'Shop', name: 'Workloads' }, { ...portal!, id: 'c', group: 'Prod', system: 'Shop', name: 'Seite' }] };
  });
  const groups = () => [...document.querySelectorAll('.group h2')].map((it) => it.textContent);
  const group = (name: string) => [...document.querySelectorAll('.group')].find((it) => it.querySelector('h2')!.textContent === name)!;
  expect(groups()).toEqual(['Test', 'Prod']);
  button('Nach unten', group('Test')).click();
  await vi.waitFor(() => expect(groups()).toEqual(['Prod', 'Test']));

  document.querySelector<HTMLButtonElement>('button.words')!.click();
  expect(document.querySelectorAll('.system ul strong')).toHaveLength(2);
  button('Nach unten', document.querySelector('.system ul')!).click();
  await vi.waitFor(() => expect(mock.config.entries.map((it) => it.id)).toEqual(['c', 'b', 'a']));

  const adder = document.querySelector<HTMLSelectElement>('.system .adder')!;
  adder.value = 'tcp';
  adder.dispatchEvent(new Event('change'));
  await vi.waitFor(() => expect(field('system').value).toBe('Shop'));
  expect(field('group').value).toBe('Prod');
  expect(document.querySelector<HTMLElement>('dialog .symbols')!.hidden).toBe(true);
  button('Abbrechen', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(document.querySelector('dialog')).toBeNull());

  button('Umbenennen …', group('Prod')).click();
  field('group').value = 'Live';
  button('Sichern', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(groups()).toEqual(['Live', 'Test']));
  button('Bearbeiten …', document.querySelector('.system')!).click();
  field('system').value = 'Laden';
  field('group').value = 'Test';
  button('Sichern', document.querySelector('dialog')!).click();
  await vi.waitFor(() => expect(groups()).toEqual(['Test']));
  expect(mock.config.entries.map(({ group: name, system }) => [name, system])).toEqual([['Test', 'Laden'], ['Test', 'Laden'], ['Test', undefined]]);
});

test('deleting asks first', async () => {
  const mock = await open('settings');
  button('Portal löschen').click();
  expect(mock.config.entries).toHaveLength(2);
  button('Portal löschen').click();
  await vi.waitFor(() => expect(mock.config.entries).toHaveLength(1));
});

test('a broken file is shown and left alone', async () => {
  const mock = await open('settings', (it) => (it.problem = 'expected value at line 1'));
  expect(text()).toContain('expected value at line 1');
  expect(document.querySelector('nav')).toBeNull();
  expect(called(mock, 'save_config')).toEqual([]);
});

test('the popover asks once whether to look for new versions', async () => {
  const mock = await open('popover', (it) => (it.updates = { ...it.updates, ask: true }));
  expect(text()).toContain('nach einer neuen Version suchen?');
  button('Ja').click();
  await vi.waitFor(() => expect(document.querySelector<HTMLElement>('.offer')!.hidden).toBe(true));
  expect(called(mock, 'allow_updates')).toEqual([{ on: true }]);
});

test('a new version is installed only on request', async () => {
  const mock = await open('popover');
  expect(document.querySelector<HTMLElement>('.offer')!.hidden).toBe(true);
  await mock.showUpdates({ version: '0.2.0' });
  expect(text()).toContain('NuskuWatch 0.2.0 ist verfügbar.');
  expect(called(mock, 'install_update')).toEqual([]);
  button('Installieren').click();
  await vi.waitFor(() => expect(text()).toContain('Lade Update … 42 %'));
  expect(called(mock, 'install_update')).toHaveLength(1);
  expect(button('Installieren')).toBeUndefined();
});

test('the settings look for a new version', async () => {
  const mock = await open('settings');
  button('Allgemein').click();
  button('Nach Updates suchen').click();
  await vi.waitFor(() => expect(text()).toContain('NuskuWatch 0.1.0 ist aktuell.'));
  mock.newVersion = '0.2.0';
  button('Nach Updates suchen').click();
  await vi.waitFor(() => expect(button('Installieren')).toBeDefined());
});

test('saving other settings does not answer the question about updates', async () => {
  const mock = await open('settings', (it) => {
    it.updates = { ...it.updates, ask: true };
    it.config = { ...it.config, settings: { ...it.config.settings, updateCheck: 'ask' } };
  });
  button('Allgemein').click();
  button('Sichern').click();
  await vi.waitFor(() => expect(called(mock, 'save_config')).toHaveLength(1));
  expect(mock.config.settings.updateCheck).toBe('ask');
});

test('a build without a key says nothing about updates', async () => {
  await open('settings', (it) => (it.updates = { ...it.updates, supported: false }));
  button('Allgemein').click();
  expect(document.querySelector('[name="updates"]')).toBeNull();
  expect(document.querySelector<HTMLElement>('.version')!.hidden).toBe(true);
});

test('the settings follow the menu when the start at login is switched there', async () => {
  const mock = await open('settings');
  button('Allgemein').click();
  const tick = () => [...document.querySelectorAll('label')].find((it) => it.textContent!.includes('Bei der Anmeldung starten'))!.querySelector('input')!;
  expect(tick().checked).toBe(false);
  await mock.switchAutostart(true);
  expect(tick().checked).toBe(true);
  button('Grafana').click();
  button('Allgemein').click();
  expect(tick().checked).toBe(true);
});

test('NuskuBoard may open pages only after the user has allowed it', async () => {
  const mock = await open('settings', (it) => (it.config.settings.remote = false));
  button('Allgemein').click();
  expect(called(mock, 'pairing')).toEqual([]);
  await mock.changeOutside(({ settings }) => ({ settings: { ...settings, remote: true } }));
  await vi.waitFor(() => expect(document.querySelector('.pairing')!.textContent).toContain('mac.local'));
  button('Neuer Code').click();
  await vi.waitFor(() => expect(document.querySelector('.pairing')!.textContent).toContain('NEW0-NEW0-NEW0-NEW0'));
});

test('the list says who checks, if NuskuBoard is connected', async () => {
  const mock = await open('popover', (it) => (it.status = { ...it.status, board: true }));
  const text = () => document.querySelector('.checker')!.textContent;
  expect(text()).toContain('NuskuBoard');
  await mock.show({ board: false });
  expect(text()).toContain('prüft selbst');
  await mock.show({ board: null });
  expect(document.querySelector<HTMLElement>('.checker')!.hidden).toBe(true);
});

test('the list shows the line to NuskuBoard', async () => {
  const mock = await open('popover', (it) => (it.status = { ...it.status, line: { connected: true, problem: null } }));
  const title = () => document.querySelector<HTMLElement>('header .connection')?.title;
  expect(title()).toBe('Mit NuskuBoard verbunden');
  await mock.show({ line: { connected: false, problem: null } });
  expect(title()).toBe('Nicht mit NuskuBoard verbunden');
  await mock.show({ line: null });
  expect(title()).toBeUndefined();
});

const dialog = () => document.querySelector('dialog')!;
/** Until the page has loaded what has changed. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 20));
const ids = (mock: Mock) => mock.config.entries.map((it) => it.id);
const general = (name: string) => document.querySelector<HTMLInputElement>(`form [name="${name}"]`)!;

test('what the other device adds survives an action on a list that was drawn before', async () => {
  const mock = await open('settings');
  button('Bearbeiten …').click();
  await mock.changeOutside(({ entries }) => ({ entries: [...entries, { ...entries[0]!, id: 'new', name: 'Neu' }] }));
  await settle();
  const pause = button('Pausieren');
  button('Abbrechen', dialog()).click();
  // The list follows once the dialog is gone.
  await vi.waitFor(() => expect(text()).toContain('Neu'));
  // Even a button from before does no harm.
  pause.click();
  await vi.waitFor(() => expect(mock.config.entries[0]!.paused).toBe(true));
  expect(ids(mock)).toEqual(['a', 'b', 'new']);
});

test('a list behind a field with the focus is drawn when it leaves', async () => {
  const mock = await open('settings');
  const kind = document.querySelector('select')!;
  kind.focus();
  await mock.changeOutside(({ entries }) => ({ entries: entries.slice(1) }));
  await settle();
  expect(text()).toContain('Portal');
  kind.blur();
  await vi.waitFor(() => expect(text()).not.toContain('Portal'));
});

test('an edited entry keeps what was changed elsewhere in its other fields', async () => {
  const mock = await open('settings');
  button('Bearbeiten …').click();
  await mock.changeOutside(({ entries }) => ({ entries: entries.map((it) => (it.id === 'a' ? { ...it, paused: true } : it)) }));
  await settle();
  field('name').value = 'Eingang';
  button('Sichern', dialog()).click();
  await vi.waitFor(() => expect(mock.config.entries[0]).toMatchObject({ name: 'Eingang', paused: true }));
});

test('a system can be changed although the configuration was loaded again', async () => {
  const mock = await open('settings', (it) => (it.config = { ...it.config, entries: it.config.entries.map((entry) => ({ ...entry, group: 'Prod', system: 'Shop' })) }));
  button('Bearbeiten …', document.querySelector('.system')!).click();
  await mock.changeOutside(({ settings }) => ({ settings: { ...settings, hold: 5 } }));
  await settle();
  field('system').value = 'Laden';
  button('Sichern', dialog()).click();
  await vi.waitFor(() => expect(mock.config.entries.map((it) => it.system)).toEqual(['Laden', 'Laden']));
  expect(mock.config.settings.hold).toBe(5);

  // One that is gone keeps the dialog open.
  await vi.waitFor(() => expect(dialog()).toBeNull());
  button('Bearbeiten …', document.querySelector('.system')!).click();
  await mock.changeOutside(() => ({ entries: [] }));
  await settle();
  button('Sichern', dialog()).click();
  await vi.waitFor(() => expect(dialog().textContent).toContain('„Laden“ gibt es nicht mehr.'));
});

test('the general settings keep the input and store nothing else', async () => {
  const mock = await open('settings');
  button('Allgemein').click();
  general('kubectl').value = '/x';
  await mock.changeOutside(({ settings }) => ({ settings: { ...settings, interval: 300 } }));
  await settle();
  expect(general('kubectl').value).toBe('/x');
  button('Sichern').click();
  await vi.waitFor(() => expect(mock.config.settings).toMatchObject({ kubectl: '/x', interval: 300 }));
  await vi.waitFor(() => expect(general('interval').value).toBe('300'));
  expect(called(mock, 'set_autostart')).toEqual([]);
});

test('the general settings say where the configuration came from and where things are', async () => {
  const mock = await open('settings');
  button('Allgemein').click();
  expect(document.querySelector('.adopted')).toBeNull();
  expect([...document.querySelectorAll('.path')].map((it) => it.textContent!.split('/').at(-1))).toEqual(['config.json', 'nuskuwatch.log']);
  mock.adopted = new Date().setHours(14, 5);
  await mock.changeOutside(() => ({}));
  await vi.waitFor(() => expect(document.querySelector('.adopted')!.textContent).toBe('Konfiguration um 14:05 vom anderen Gerät übernommen'));
});

test('the question before deleting goes away with a tap elsewhere', async () => {
  const mock = await open('settings');
  button('Portal löschen').click();
  expect(button('Portal löschen').textContent).toBe('Löschen?');
  document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
  document.body.dispatchEvent(new Event('click', { bubbles: true }));
  expect(button('Portal löschen').textContent).toBe('✕');
  button('Portal löschen').click();
  await settle();
  expect(mock.config.entries).toHaveLength(2);
});

test('the list says why the line to NuskuBoard is broken', async () => {
  await open('popover', (it) => (it.status = { ...it.status, board: false, line: { connected: false, problem: 'Der Code stimmt nicht' } }));
  expect(document.querySelector<HTMLElement>('header .connection')!.title).toBe('Nicht mit NuskuBoard verbunden: Der Code stimmt nicht');
  expect(document.querySelector('.checker')!.textContent).toMatch(/prüft selbst: Der Code stimmt nicht$/);
});

test('a button that is being pressed is not replaced, and the focus stays on it', async () => {
  const mock = await open('popover');
  const check = () => document.querySelector<HTMLButtonElement>('[data-id="Portal"] [data-control="check"]')!;
  const before = check();
  before.dispatchEvent(new Event('pointerdown', { bubbles: true }));
  await mock.show({});
  expect(check()).toBe(before);
  before.click();
  expect(called(mock, 'check_now')).toEqual([{ id: 'Portal' }]);
  await vi.waitFor(() => expect(check()).not.toBe(before));
  check().focus();
  await mock.show({});
  expect(document.activeElement).toBe(check());
});
