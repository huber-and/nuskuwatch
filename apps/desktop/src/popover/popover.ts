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

import ipadCheck from '@tabler/icons/outline/device-ipad-check.svg?raw';
import ipadX from '@tabler/icons/outline/device-ipad-x.svg?raw';
import refresh from '@tabler/icons/outline/refresh.svg?raw';
import settings from '@tabler/icons/outline/settings.svg?raw';
import { t } from '@nuskuwatch/ui/core/i18n';
import { describe, grouped, isProblem, STATE_LABELS, timeOfDay, title as titleOf, type System } from '@nuskuwatch/ui/core/states';
import type { Detail, EntryStatus, Status } from '@nuskuwatch/ui/platform/backend';
import { element } from '@nuskuwatch/ui/ui/dom';
import { lamp } from '@nuskuwatch/ui/ui/lamp';
import { settled } from '@nuskuwatch/ui/ui/settled';
import { icon, picture, symbol, systemSymbol } from '@nuskuwatch/ui/ui/symbol';
import { call, on, type Updates } from '../platform/backend';
import { installHint, installLabel, updateText } from '../ui/updates';

const content = document.getElementById('content')!;
const head = element('header');
const list = element('div', 'list');
/** As high as its content. The list around it fills the window. */
const rows = element('div');
list.append(rows);
const notice = element('div', 'notice');
notice.setAttribute('role', 'alert');
notice.hidden = true;
/** Offers a new version, or asks whether to look for some. */
const offer = element('div', 'offer');
offer.hidden = true;
/** Who does the checks, if NuskuBoard is connected. */
const checker = element('small', 'checker');
content.append(head, offer, notice, list, checker);

/** Systems and entries whose details the user has opened or closed. The others show them while something is wrong. */
const toggled = new Map<string, boolean>();
let status: Status;
let logProblem: string | null = null;

/** `control` tells it from the others of the same entry, so that it gets the focus back. */
function button(text: string, title: string, control: string, action: () => unknown): HTMLButtonElement {
  const node = element('button', '', text);
  node.type = 'button';
  node.title = title;
  node.dataset.control = control;
  node.addEventListener('click', (event) => {
    event.stopPropagation();
    void run(action);
  });
  return node;
}

async function run(action: () => unknown): Promise<void> {
  notice.hidden = true;
  try {
    await action();
  } catch (error) {
    notice.textContent = String(error);
    notice.hidden = false;
  }
  fit();
}

function iconButton(svg: string, title: string, control: string, action: () => unknown): HTMLButtonElement {
  const node = button('', title, control, action);
  node.setAttribute('aria-label', title);
  node.append(icon(svg));
  return node;
}

/** The line to NuskuBoard. */
function connection({ connected, problem }: NonNullable<Status['line']>): HTMLElement {
  const node = icon(connected ? ipadCheck : ipadX);
  node.classList.add('connection', connected ? 'connected' : 'broken');
  const label = connected ? t('Mit NuskuBoard verbunden', 'Connected with NuskuBoard') : t('Nicht mit NuskuBoard verbunden', 'Not connected with NuskuBoard');
  node.title = problem ? `${label}: ${problem}` : label;
  node.setAttribute('role', 'img');
  node.setAttribute('aria-label', node.title);
  return node;
}

function render(): void {
  const focused = focusedControl();
  const { entries, mutedUntil, problem, overall, line } = status;
  const mute = mutedUntil
    ? button(t(`Stumm bis ${timeOfDay(mutedUntil)}`, `Muted until ${timeOfDay(mutedUntil)}`), t('Meldungen wieder zeigen', 'Show notifications again'), 'mute', () => call('mute', { until: null }))
    : undefined;
  const check = iconButton(refresh, t('Alles jetzt prüfen', 'Check everything now'), 'check', () => call('check_now', { id: null }));
  check.classList.toggle('busy', entries.some((entry) => entry.checking));
  head.replaceChildren(
    lamp(overall), element('h1', '', titleOf(entries)), ...(mute ? [mute] : []),
    ...(line ? [connection(line)] : []), check,
    iconButton(settings, t('Einstellungen', 'Settings'), 'settings', () => call('show_settings')),
  );

  checker.hidden = status.board == null;
  const who = status.board
    ? t('Geprüft von NuskuBoard', 'Checked by NuskuBoard')
    : t('NuskuBoard meldet sich nicht, dieser Computer prüft selbst', 'NuskuBoard is silent, so this computer checks by itself');
  checker.textContent = line?.problem ? `${who}: ${line.problem}` : who;

  if (problem) {
    const text = t('Die Konfiguration ist ungültig: ', 'The configuration is invalid: ') + problem;
    rows.replaceChildren(element('p', 'empty', text));
  } else if (!entries.length) {
    rows.replaceChildren(element('p', 'empty', t('Noch nichts zu überwachen. Einträge legst du in den Einstellungen an.', 'Nothing to watch yet. Add entries in the settings.')));
  } else {
    rows.replaceChildren(...grouped(entries).map((group) => {
      const section = element('section');
      if (group.name) section.append(element('h2', '', group.name));
      section.append(...group.systems.map((system) => (system.several ? systemRow(system) : row(system.entries[0]!))));
      return section;
    }));
  }
  if (focused) content.querySelector<HTMLElement>(focused)?.focus();
  fit();
}

/** How to find it again after everything was drawn anew. */
function focusedControl(): string | undefined {
  const node = document.activeElement as HTMLElement | null;
  const control = node?.dataset.control;
  if (!control) return undefined;
  const id = node.closest<HTMLElement>('[data-id]')?.dataset.id;
  return `${id === undefined ? 'header' : `[data-id="${CSS.escape(id)}"]`} [data-control="${control}"]`;
}

/** For what the user has not asked for. */
const draw = settled(render);

/** Without the parameters. In Grafana they hold a whole query. */
const address = (link: string) => link.split('?')[0]!;

/** Several checks under the name of what they are about. */
function systemRow(system: System): HTMLElement {
  const { key, name, state, entries } = system;
  const node = element('article', `system ${state}`);
  node.dataset.id = key;
  const open = toggled.get(key) ?? isProblem(state);
  const line = element('div', 'line');
  const title = button(name, open ? t('Einklappen', 'Collapse') : t('Ausklappen', 'Expand'), 'name', () => {
    toggled.set(key, !open);
    render();
  });
  title.classList.add('name');
  title.setAttribute('aria-expanded', String(open));
  line.append(systemSymbol(system), title);
  const charts = entries.find((entry) => entry.hasDashboard);
  if (charts) line.append(chartsButton(charts.id));
  const active = entries.filter((entry) => entry.state !== 'paused');
  if (active.length) {
    const again = button('↻', t('Jetzt prüfen', 'Check now'), 'check', () => Promise.all(active.map(({ id }) => call('check_now', { id }))));
    again.classList.toggle('busy', active.some((entry) => entry.checking));
    again.setAttribute('aria-label', again.title);
    line.append(again);
  }
  node.append(line);
  if (open) {
    const checks = element('div', 'checks');
    checks.append(...entries.map((entry) => row(entry, true)));
    node.append(checks);
  } else {
    node.append(element('div', 'message', entries.map((entry) => (entry.state === 'ok' ? entry.name : `${entry.name}: ${STATE_LABELS[entry.state]}`)).join(' · ')));
  }
  return node;
}

/** `inside` a system the symbol only tells the kind of check. */
function row(entry: EntryStatus, inside = false): HTMLElement {
  const { id, outcome } = entry;
  const node = element('article', entry.state);
  node.dataset.id = id;
  const line = element('div', 'line');
  // A button only where a click does something.
  const name = entry.link ? button(entry.name, t(`${address(entry.link)} öffnen`, `Open ${address(entry.link)}`), 'name', () => call('open_link', { id, detail: null })) : element('span', '', entry.name);
  name.classList.add('name');
  line.append(symbol(inside ? { ...entry, symbol: '' } : entry, entry.state), name);
  if (outcome?.latencyMs != null) line.append(element('span', 'latency', `${outcome.latencyMs} ms`));
  // Those of a system are next to its name.
  if (entry.hasDashboard && !inside) line.append(chartsButton(id));
  if (entry.hasLog) line.append(logButton(id, null));
  if (entry.confirmable) {
    const seen = button('✓', t('Gesehen: ausblenden, bis neue Zeilen kommen', 'Seen: hide until there are new lines'), 'seen', () => call('confirm', { id }));
    seen.setAttribute('aria-label', seen.title);
    line.append(seen);
  }
  const again = button('↻', t('Jetzt prüfen', 'Check now'), 'check', () => call('check_now', { id }));
  again.classList.toggle('busy', entry.checking);
  again.setAttribute('aria-label', again.title);
  if (entry.state !== 'paused') line.append(again);
  node.append(line);

  const message = element('div', 'message', describe(entry));
  node.append(message);
  const details = outcome?.details ?? [];
  // A single one says nothing that the entry does not say itself, except for its link.
  if (details.length > 1 || details[0]?.link) {
    const open = toggled.get(id) ?? isProblem(entry.state);
    const toggle = button(open ? '▾' : '▸', open ? t('Einklappen', 'Collapse') : t('Ausklappen', 'Expand'), 'toggle', () => {
      toggled.set(id, !open);
      render();
    });
    toggle.className = 'toggle';
    toggle.setAttribute('aria-expanded', String(open));
    toggle.setAttribute('aria-label', toggle.title);
    message.prepend(toggle);
    if (open) node.append(detailList(entry, details));
  }
  return node;
}

function detailList(entry: EntryStatus, details: readonly Detail[]): HTMLElement {
  const items = element('ul');
  const sorted = details.map((detail, index) => ({ detail, index }));
  sorted.sort((a, b) => Number(isProblem(b.detail.state)) - Number(isProblem(a.detail.state)));
  for (const { detail, index } of sorted) {
    const item = element('li');
    item.title = detail.message;
    const name = detail.link ? button(detail.name, t('In Grafana öffnen', 'Open in Grafana'), `name-${index}`, () => call('open_link', { id: entry.id, detail: index })) : element('span', '', detail.name);
    name.classList.add('name');
    item.append(lamp(detail.state), name, element('span', 'latency', detail.message));
    if (detail.workload) item.append(logButton(entry.id, index));
    items.append(item);
  }
  return items;
}

function chartsButton(id: string): HTMLButtonElement {
  const node = button('', t('Diagramme zeigen', 'Show the charts'), 'charts', () => call('show_dashboard', { id }));
  node.setAttribute('aria-label', node.title);
  node.append(picture('chart-line', 'http'));
  return node;
}

function logButton(id: string, detail: number | null): HTMLButtonElement {
  const node = button('Log', logProblem ?? t('Log in NabuEdit zeigen', 'Show the log in NabuEdit'), `log-${detail ?? ''}`, async () => {
    node.disabled = true;
    try {
      await call('open_log', { id, detail, zone: -new Date().getTimezoneOffset() });
    } finally {
      node.disabled = false;
    }
  });
  node.disabled = logProblem !== null;
  return node;
}

function showUpdates(updates: Updates): void {
  const text = updateText(updates);
  offer.hidden = !text && !updates.ask;
  if (text) {
    const install = button(installLabel(), installHint(), 'install', () => call('install_update'));
    offer.replaceChildren(element('span', '', text), ...(updates.step ? [] : [install]));
  } else if (updates.ask) {
    const answer = (label: string, on: boolean) => button(label, '', on ? 'yes' : 'no', () => call('allow_updates', { on }));
    const question = element('span', '', t('Täglich bei GitHub nach einer neuen Version suchen?', 'Look for a new version on GitHub every day?'));
    question.title = t('Installiert wird nur, was du bestätigst. Das lässt sich in den Einstellungen ändern.', 'Nothing is installed without your consent. You can change this in the settings.');
    offer.replaceChildren(question, answer(t('Ja', 'Yes'), true), answer(t('Nein', 'No'), false));
  }
  fit();
}

let height = 0;

/** The window is as high as its content, up to a limit that the backend sets. */
function fit(): void {
  const border = document.body.offsetHeight - document.body.clientHeight;
  const wanted = Math.ceil(head.offsetHeight + offer.offsetHeight + notice.offsetHeight + rows.offsetHeight + checker.offsetHeight + border);
  if (wanted === height) return;
  height = wanted;
  void call('resize_popover', { height });
}

document.addEventListener('keydown', (event) => {
  if (event.key === 'Escape') void call('hide_popover');
});

async function lookForNabuEdit(): Promise<void> {
  const problem = await call('log_problem');
  if (problem === logProblem) return;
  logProblem = problem;
  draw();
}

await on('status', (next) => {
  status = next;
  draw();
});
await on('config', () => void lookForNabuEdit());
await on('updates', showUpdates);
status = await call('status');
render();
showUpdates(await call('updates'));
await lookForNabuEdit();
window.addEventListener('focus', () => {
  draw();
  void lookForNabuEdit();
});
// Keeps "for 5 min" current.
setInterval(() => document.hasFocus() && draw(), 10_000);
