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

import imacCheck from '@tabler/icons/outline/device-imac-check.svg?raw';
import imacX from '@tabler/icons/outline/device-imac-x.svg?raw';
import imac from '@tabler/icons/outline/device-imac.svg?raw';
import refresh from '@tabler/icons/outline/refresh.svg?raw';
import settings from '@tabler/icons/outline/settings.svg?raw';
import { t } from '@nuskuwatch/ui/core/i18n';
import { describe, grouped, isProblem, STATE_LABELS, timeOfDay, title, worst, type System } from '@nuskuwatch/ui/core/states';
import { closer, type Closer } from '@nuskuwatch/ui/dashboard/closer';
import type { Detail, EntryStatus, Status } from '@nuskuwatch/ui/platform/backend';
import { element } from '@nuskuwatch/ui/ui/dom';
import { lamp } from '@nuskuwatch/ui/ui/lamp';
import { settled } from '@nuskuwatch/ui/ui/settled';
import { icon, picture, symbol, systemSymbol } from '@nuskuwatch/ui/ui/symbol';
import { call, on, type Page } from '../platform/backend';

const content = document.getElementById('content')!;
let status: Status;
/** The entries when they were fine for the last time. */
const good = new Map<string, EntryStatus>();
/** Since when the others fail. */
const failed = new Map<string, number>();
/** When a server has answered for the last time. */
let lastGood = 0;

/** Fewer say nothing about the connection. */
const ENOUGH = 3;
/** More cards than these would push everything else off the screen. */
const CARDS = 6;
/** Someone who chose a group wants to read it, even if the next one is due. */
const READING = 60;

/** Seconds per group. 0: only by hand. */
let rotate = 0;
let playing = true;
let current: string | undefined;
/** A system that is shown on its own, with its charts. */
let opened: Closer | undefined;
let turn: ReturnType<typeof setTimeout> | undefined;

/** Whether pages can be opened on a computer. */
let computer = false;
/** What came of it. It does not go away with what is drawn anew. */
const notice = element('p', 'toast');
notice.setAttribute('role', 'status');
notice.hidden = true;
document.body.append(notice);
let noticeEnd: ReturnType<typeof setTimeout> | undefined;

function say(text: string, seconds: number): void {
  notice.textContent = text;
  notice.hidden = false;
  clearTimeout(noticeEnd);
  noticeEnd = setTimeout(() => (notice.hidden = true), seconds * 1000);
}

/** Opens a page on the computer. Most need a sign-in, which is there already. */
function elsewhere(label: string, page: () => Page): HTMLButtonElement {
  const node = button('', label, async () => {
    node.disabled = true;
    try {
      await call('open_on_computer', { request: page() });
      say(t('Am Computer geöffnet', 'Opened on the computer'), 3);
    } catch (error) {
      say(String(error), 10);
    } finally {
      node.disabled = false;
    }
  });
  node.classList.add('elsewhere');
  node.append(icon(imac));
  return node;
}

/** A look that failed counts here even if it has to fail again to be a problem. */
const failing = (entry: EntryStatus) => entry.unconfirmed || entry.state === 'down' || entry.state === 'unknown';

/** Whether it is rather the iPad that is cut off than every single server. */
function cutOff({ entries }: Status): boolean {
  if (!navigator.onLine) return true;
  const active = entries.filter((entry) => entry.state !== 'paused' && !entry.off);
  return active.length >= ENOUGH && active.every((entry) => entry.checked !== null && failing(entry));
}

/** The servers fail one after another when the connection is lost, so each entry is remembered as it was before. */
function remember({ entries }: Status): void {
  for (const entry of entries) {
    if (failing(entry)) {
      if (!failed.has(entry.id)) failed.set(entry.id, entry.checked ?? 0);
      continue;
    }
    failed.delete(entry.id);
    good.set(entry.id, entry);
    // One that is turned off answers best without a connection.
    if (entry.state !== 'paused' && !entry.off) lastGood = Math.max(lastGood, entry.checked ?? 0);
  }
  for (const id of good.keys()) if (!entries.some((entry) => entry.id === id)) good.delete(id);
}

/** What was known while there was a connection. An entry that failed while others still answered was really down. */
function beforeLoss(now: Status): Status {
  const entries = now.entries.map((entry) => (failing(entry) && failed.get(entry.id)! >= lastGood ? good.get(entry.id) : undefined) ?? entry);
  return { ...now, entries };
}

function button(text: string, label: string, action: () => unknown): HTMLButtonElement {
  const node = element('button', '', text);
  node.type = 'button';
  node.setAttribute('aria-label', label);
  node.addEventListener('click', () => void action());
  return node;
}

function render(): void {
  const lost = cutOff(status);
  const shown = lost ? beforeLoss(status) : status;
  document.body.classList.toggle('lost', lost);
  content.replaceChildren(header(shown, lost), ...(opened ? [opened.node] : body(shown, lost)));
}

/** For what nobody has tapped on. */
const draw = settled(render);

/** The line to NuskuWatch. A tap says it in words. */
function lineButton({ connected, problem }: NonNullable<Status['line']>): HTMLButtonElement {
  const label = connected ? t('Mit NuskuWatch verbunden', 'Connected with NuskuWatch') : t('Nicht mit NuskuWatch verbunden', 'Not connected with NuskuWatch');
  const node = button('', label, () => say(problem ? `${label}: ${problem}` : label, problem ? 10 : 3));
  node.classList.add('connection', connected ? 'connected' : 'broken');
  node.append(icon(connected ? imacCheck : imacX));
  return node;
}

function header({ entries, overall }: Status, lost: boolean): HTMLElement {
  const head = element('header');
  const words = element('div', 'words');
  const last = Math.max(0, ...entries.map((entry) => entry.checked ?? 0));
  const waiting = entries.length > 0 && !last;
  words.append(element('h1', '', lost ? t('Keine Verbindung', 'No connection') : waiting ? t('Wird geprüft …', 'Checking …') : entries.length ? title(entries) : 'NuskuBoard'));
  if (lost && lastGood) words.append(element('p', '', t(`Stand von ${timeOfDay(lastGood)}`, `As of ${timeOfDay(lastGood)}`)));
  else if (!lost && last) words.append(element('p', '', t(`Zuletzt geprüft um ${timeOfDay(last)}`, `Last checked at ${timeOfDay(last)}`)));
  const check = button('', t('Alles jetzt prüfen', 'Check everything now'), () => {
    opened?.reload();
    return call('check_now', { id: null });
  });
  check.append(icon(refresh));
  const setup = button('', t('Einstellungen', 'Settings'), () => location.assign('settings.html'));
  setup.append(icon(settings));
  check.classList.toggle('busy', status.entries.some((entry) => entry.checking));
  head.append(
    lamp(lost ? 'unknown' : overall), words, element('time', '', timeOfDay(Date.now())), ...(status.line ? [lineButton(status.line)] : []), check, setup,
  );
  return head;
}

function body({ entries, problem }: Status, lost: boolean): HTMLElement[] {
  if (problem) return [element('p', 'empty', t('Die Konfiguration ist ungültig: ', 'The configuration is invalid: ') + problem)];
  if (!entries.length) {
    return [element('p', 'empty', t('Noch nichts zu überwachen. In den Einstellungen (⚙) lädst du die Konfiguration von NuskuWatch oder legst Einträge an.', 'Nothing to watch yet. In the settings (⚙) you can load the configuration of NuskuWatch or add entries.'))];
  }
  // What cannot be asked stays a tile: a missing token would otherwise fill the screen.
  // Without a connection the problems would be about the iPad and not about the servers.
  const groups = grouped(entries);
  const wrong = (state: EntryStatus['state']) => groups.flatMap((group) => group.systems).filter((system) => system.state === state);
  const all = lost ? [] : [...wrong('down'), ...wrong('warning')];
  const cards = all.slice(0, CARDS);
  const others = all.slice(CARDS).map((system) => [system.group, system.name].filter(Boolean).join(' › '));
  const problems = element('section', 'cards');
  problems.append(...cards.map(card));
  const more = element('p', 'more', t(`Und ${others.length} weitere: ${others.join(', ')}`, `And ${others.length} more: ${others.join(', ')}`));
  const names = groupNames(entries);
  if (current === undefined || !names.includes(current)) current = names[0]!;
  const rest = groups.find((group) => group.name === current)!.systems.filter((system) => !cards.includes(system));
  const tiles = element('section', 'tiles');
  tiles.append(...rest.map(tile));
  const shown = rest.length ? tiles : element('p', 'empty', t('Alle Einträge dieser Gruppe stehen oben.', 'All entries of this group are above.'));
  return [...(cards.length ? [problems] : []), ...(others.length ? [more] : []), ...(names.length > 1 ? [tabs(entries, names, lost)] : []), shown];
}

/** In the order of the settings: a tab that moves is hard to find. */
function groupNames(entries: readonly EntryStatus[]): string[] {
  return [...new Set(entries.map((entry) => entry.group))];
}

function tabs(entries: readonly EntryStatus[], names: readonly string[], lost: boolean): HTMLElement {
  const bar = element('nav', 'groups');
  for (const name of names) {
    const tab = button('', name || t('Weitere', 'Others'), () => show(name, Math.max(rotate, READING)));
    const state = lost ? 'unknown' : worst(entries.filter((entry) => entry.group === name).map((entry) => entry.state));
    tab.append(lamp(state), name || t('Weitere', 'Others'));
    if (name === current) tab.setAttribute('aria-current', 'true');
    bar.append(tab);
  }
  if (rotate) {
    bar.append(button(playing ? '⏸' : '▶', playing ? t('Wechsel anhalten', 'Stop changing groups') : t('Gruppen wechseln', 'Change groups'), () => {
      playing = !playing;
      schedule(rotate);
      render();
    }));
  }
  return bar;
}

function show(name: string, seconds: number): void {
  current = name;
  schedule(seconds);
  render();
}

function schedule(seconds: number): void {
  clearTimeout(turn);
  if (!rotate || !playing || opened) return;
  turn = setTimeout(() => {
    const names = groupNames(status.entries);
    current = names[(names.indexOf(current ?? '') + 1) % names.length] ?? '';
    schedule(rotate);
    draw();
  }, seconds * 1000);
}

/** With a dashboard, a tap anywhere shows its charts. The name is a button for those who do not tap. */
function name(node: HTMLElement, system: System): HTMLElement[] {
  const id = system.entries.find((entry) => entry.hasDashboard)?.id;
  if (id === undefined) return [element('strong', 'name', system.name)];
  const open = button(system.name, t(`Diagramme von „${system.name}“ zeigen`, `Show the charts of "${system.name}"`), () => look(system, id));
  open.className = 'name';
  node.classList.add('charts');
  node.addEventListener('click', (event) => {
    if (!(event.target as Element).closest('button')) look(system, id);
  });
  return [open, picture('chart-line', 'http')];
}

function look(system: System, id: string): void {
  const top = scrollY;
  const back = () => {
    opened?.close();
    opened = undefined;
    schedule(rotate);
    render();
    scrollTo(0, top);
  };
  const charts = (span: () => number) => elsewhere(t('Dashboard am Computer öffnen', 'Open the dashboard on the computer'), () => ({ open: 'dashboard', id, span: span() }));
  opened = closer(system, id, back, computer ? charts : undefined);
  clearTimeout(turn);
  render();
  scrollTo(0, 0);
}

/** Something that is wrong, readable from afar. What is fine in the same system follows in short. */
function card(system: System): HTMLElement {
  const node = element('article', system.state);
  const head = element('div', 'line');
  head.append(systemSymbol(system), ...name(node, system));
  if (system.group) head.append(element('span', 'group', system.group));
  node.append(head);
  const wrong = system.entries.filter((entry) => entry.state === 'down' || entry.state === 'warning');
  for (const entry of wrong) {
    const message = element('p', 'message');
    const words = element('span');
    message.append(words);
    if (system.several) words.append(symbol({ ...entry, symbol: '' }, entry.state), element('b', '', entry.name), ' · ');
    words.append(describe(entry));
    if (computer && entry.link) {
      message.append(elsewhere(t(`„${entry.name}“ am Computer öffnen`, `Open "${entry.name}" on the computer`), () => ({ open: 'link', id: entry.id })));
    }
    if (entry.confirmable) {
      message.append(button(t('Gesehen', 'Seen'), t(`„${entry.name}“ als gesehen bestätigen`, `Confirm "${entry.name}" as seen`), () => call('confirm', { id: entry.id })));
    }
    node.append(message);
    const details = (entry.outcome?.details ?? []).filter((detail) => isProblem(detail.state));
    if (details.length) node.append(detailList(details));
  }
  const rest = system.entries.filter((entry) => !wrong.includes(entry));
  if (rest.length) node.append(checkList(rest));
  return node;
}

function detailList(details: readonly Detail[]): HTMLElement {
  const list = element('ul');
  const lines = details.slice(0, 4).map((detail) => {
    const item = element('li');
    item.append(lamp(detail.state), element('span', 'name', detail.name), element('span', 'said', detail.message));
    return item;
  });
  list.append(...lines);
  if (details.length > lines.length) list.append(element('li', '', t(`und ${details.length - lines.length} weitere`, `and ${details.length - lines.length} more`)));
  return list;
}

function tile(system: System): HTMLElement {
  const node = element('article', system.state);
  const head = element('div', 'line');
  head.append(systemSymbol(system), ...name(node, system));
  node.append(head);
  if (system.several) node.append(checkList(system.entries));
  else head.append(element('span', 'said', brief(system.entries[0]!)));
  return node;
}

/** One line for each check of a system, with the symbol of its kind. */
function checkList(entries: readonly EntryStatus[]): HTMLElement {
  const list = element('ul', 'checks');
  list.append(...entries.map((entry) => {
    const item = element('li');
    item.append(symbol({ ...entry, symbol: '' }, entry.state), element('span', 'name', entry.name), element('span', 'said', brief(entry)));
    return item;
  }));
  return list;
}

/** The one thing worth knowing about an entry that needs no attention. */
function brief({ state, kind, outcome }: EntryStatus): string {
  if (state === 'paused') return STATE_LABELS.paused;
  if (!outcome) return '…';
  // How long a certificate lasts says more than how fast it was read.
  return outcome.latencyMs === null || kind === 'tls' || isProblem(state) ? outcome.message : `${outcome.latencyMs} ms`;
}

await on('status', (next) => {
  status = next;
  remember(status);
  draw();
});
status = await call('status');
remember(status);
const { settings: chosen } = (await call('load_config')).config;
rotate = chosen.rotate;
computer = chosen.computer !== '';
schedule(rotate);
render();
void call('keep_awake', { on: true });
for (const event of ['online', 'offline']) window.addEventListener(event, () => {
  draw();
  // Sooner than the next regular look.
  if (navigator.onLine) void call('check_now', { id: null });
});
// Keeps the clock and "for 5 min" current.
setInterval(draw, 10_000);
