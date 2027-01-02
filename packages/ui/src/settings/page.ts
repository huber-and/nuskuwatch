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

import { t } from '../core/i18n';
import { call, on, type Config, type ConfigView, type Entry, type Grafana, type Kind } from '../platform/backend';
import { element } from '../ui/dom';
import { Fields, formDialog } from '../ui/form';
import { picture, symbolChoice } from '../ui/symbol';
import { KIND_LABELS, newCheck, summary } from './checks';
import { dashboardField, editEntry, secretOptions } from './entry-dialog';
import { changeSystem, flat, moved, outline, systemKey, type Block, type Section } from './outline';

/** What the settings of both apps have in common: the tabs, the entries and the Grafana instances. */

export interface Panel {
  readonly title: string;
  readonly build: () => HTMLElement[];
}

const content = document.getElementById('content')!;
const notice = element('p', 'notice');
notice.setAttribute('role', 'alert');
notice.hidden = true;

export let view: ConfigView;
let panels: readonly Panel[] = [];
let panel = 0;
/** Systems whose checks are shown. */
const opened = new Set<string>();

/** Shows the panels. Those of the app come after the ones for entries and Grafana. */
export async function open(kinds: readonly Kind[], own: readonly Panel[]): Promise<void> {
  panels = [
    { title: t('Einträge', 'Entries'), build: () => entriesPanel(kinds) },
    { title: 'Grafana', build: grafanaPanel },
    ...own,
  ];
  await load();
  await on('config', () => void refresh());
}

export async function save(change: Partial<Config>, secrets: Readonly<Record<string, string>> = {}): Promise<void> {
  await call('save_config', { config: { ...view.config, ...change }, secrets });
  await load();
}

export async function load(): Promise<void> {
  view = await call('load_config');
  render();
}

/** Something else has changed the configuration, such as the other device. */
async function refresh(): Promise<void> {
  view = await call('load_config');
  // What is being typed stays. Saving it still starts from the new configuration.
  if (!document.querySelector('dialog[open]') && !document.activeElement?.matches('input, select, textarea')) render();
}

/** For actions without a dialog that could show the error. */
export async function run(action: () => Promise<unknown>): Promise<void> {
  notice.hidden = true;
  try {
    await action();
  } catch (error) {
    notice.textContent = String(error);
    notice.hidden = false;
  }
}

export function button(text: string, action: () => Promise<unknown>, title = ''): HTMLButtonElement {
  const node = element('button', '', text);
  node.type = 'button';
  if (title) {
    node.title = title;
    node.setAttribute('aria-label', title);
  }
  node.addEventListener('click', () => void run(action));
  return node;
}

function render(): void {
  if (view.problem !== null) {
    const again = button(t('Neu laden', 'Reload'), async () => {
      await call('reload_config');
      await load();
    });
    content.replaceChildren(
      element('h1', '', t('Die Konfiguration ist ungültig', 'The configuration is invalid')),
      element('p', 'error', view.problem),
      element('p', 'path', view.path),
      element('p', '', t('Die Datei bleibt, wie sie ist. Bitte berichtige sie und lade sie neu.', 'The file stays as it is. Please correct it and reload.')),
      again, notice,
    );
    return;
  }
  const tabs = element('nav');
  tabs.setAttribute('role', 'tablist');
  panels.forEach(({ title }, index) => {
    const tab = element('button', '', title);
    tab.type = 'button';
    tab.setAttribute('role', 'tab');
    tab.setAttribute('aria-selected', String(index === panel));
    tab.addEventListener('click', () => {
      panel = index;
      notice.hidden = true;
      render();
    });
    tabs.append(tab);
  });
  const body = element('div', 'panel');
  body.setAttribute('role', 'tabpanel');
  body.append(notice, ...panels[panel]!.build());
  const before = content.querySelector<HTMLElement>('.panel');
  const top = before?.dataset.panel === String(panel) ? before.scrollTop : 0;
  body.dataset.panel = String(panel);
  content.replaceChildren(tabs, body);
  body.scrollTop = top;
}

/** One line of a list with its buttons. */
function listItem(title: string, text: string, ...buttons: HTMLElement[]): HTMLElement {
  const item = element('li');
  const words = element('div', 'words');
  words.append(element('strong', '', title), element('span', '', text));
  item.append(words, ...buttons);
  return item;
}

/** A first click asks, a second one removes. */
function removeButton(what: string, action: () => Promise<unknown>): HTMLButtonElement {
  const node = element('button', '', '✕');
  node.type = 'button';
  node.title = t(`${what} löschen`, `Delete ${what}`);
  node.setAttribute('aria-label', node.title);
  node.addEventListener('click', () => {
    if (node.classList.contains('sure')) return void run(action);
    node.classList.add('sure');
    node.textContent = t('Löschen?', 'Delete?');
  });
  node.addEventListener('blur', () => {
    node.classList.remove('sure');
    node.textContent = '✕';
  });
  return node;
}

function entriesPanel(kinds: readonly Kind[]): HTMLElement[] {
  const { config } = view;
  const { entries } = config;
  const edit = (entry: Entry) => editEntry(entry, config, view.secrets.includes(`check:${entry.id}`), (changed, secret) => {
    // They may have changed while the dialog was open.
    const { entries: all } = view.config;
    const known = all.some((it) => it.id === changed.id);
    const next = known ? all.map((it) => (it.id === changed.id ? changed : it)) : [...all, changed];
    return save({ entries: next }, secret ? { [`check:${changed.id}`]: secret } : {});
  });

  const create = async (kind: Kind, group: string, system = '') => {
    if (['grafana', 'loki'].includes(kind) && !config.grafana.length) {
      throw t('Lege zuerst unter „Grafana“ eine Instanz an.', 'First add an instance under "Grafana".');
    }
    await edit({ id: crypto.randomUUID(), name: '', group, paused: false, link: '', check: newCheck(kind), ...(system ? { system } : {}), ...(kind === 'loki' ? { interval: 300 } : {}) });
  };
  const kind = element('select');
  kind.setAttribute('aria-label', t('Art', 'Kind'));
  for (const value of kinds) kind.add(new Option(KIND_LABELS[value], value));
  const add = button(t('Hinzufügen …', 'Add …'), () => create(kind.value as Kind, entries.at(-1)?.group ?? ''));
  add.className = 'primary';
  const bar = element('div', 'bar');
  bar.append(kind, add);
  if (!entries.length) return [bar, element('p', 'empty', t('Wähle eine Art und füge den ersten Eintrag hinzu.', 'Choose a kind and add the first entry.'))];

  /** Adds right where the new check belongs. */
  const adder = (group: string, system = '') => {
    const choice = element('select', 'adder');
    choice.add(new Option(t('+ Prüfung …', '+ Check …'), ''));
    for (const value of kinds) choice.add(new Option(KIND_LABELS[value], value));
    choice.setAttribute('aria-label', t(`Prüfung zu „${system || group}“ hinzufügen`, `Add a check to "${system || group}"`));
    choice.addEventListener('change', () => {
      const chosen = choice.value as Kind;
      choice.value = '';
      void run(() => create(chosen, group, system));
    });
    return choice;
  };
  const instanceName = (id: string) => config.grafana.find((it) => it.id === id)?.name ?? '?';
  const setPaused = (some: readonly Entry[], paused: boolean) => save({ entries: entries.map((it) => (some.includes(it) ? { ...it, paused } : it)) });
  const pause = (some: readonly Entry[]) => {
    const paused = some.every((it) => it.paused);
    return button(paused ? '▶' : '⏸', () => setPaused(some, !paused), paused ? t('Fortsetzen', 'Resume') : t('Pausieren', 'Pause'));
  };
  const line = (entry: Entry, arrows: HTMLElement[]) => {
    const item = listItem(
      entry.name, `${KIND_LABELS[entry.check.type]} · ${summary(entry.check, instanceName)}`, ...arrows, pause([entry]),
      button(t('Bearbeiten …', 'Edit …'), () => edit(entry)),
      removeButton(entry.name, () => save({ entries: entries.filter((it) => it !== entry) })),
    );
    item.prepend(picture(entry.system ? '' : entry.symbol, entry.check.type));
    item.classList.toggle('paused', entry.paused);
    return item;
  };

  const sections = outline(entries);
  const saveSections = (next: readonly Section[]) => save({ entries: flat(next) });
  return [bar, ...sections.map((section, at) => {
    const { group, blocks } = section;
    const saveBlocks = (next: readonly Block[]) => saveSections(sections.map((it) => (it === section ? { ...it, blocks: next } : it)));
    const node = element('section', 'group');
    const head = element('div', 'line');
    head.append(
      element('h2', '', group || t('Ohne Gruppe', 'Without a group')), ...arrows(sections, at, saveSections),
      button(t('Umbenennen …', 'Rename …'), () => renameGroup(group)), adder(group),
    );
    const list = element('ul', 'items');
    list.append(...blocks.map((block, index) => {
      const move = arrows(blocks, index, saveBlocks);
      if (!block.system) return line(block.entries[0]!, move);
      const item = systemItem(block, move, pause(block.entries));
      if (opened.has(block.key)) {
        const checks = element('ul');
        const saveChecks = (next: readonly Entry[]) => saveBlocks(blocks.map((it) => (it === block ? { ...it, entries: next } : it)));
        checks.append(...block.entries.map((entry, place) => line(entry, arrows(block.entries, place, saveChecks))));
        const last = element('li');
        last.append(adder(group, block.system));
        checks.append(last);
        item.append(checks);
      }
      return item;
    }));
    node.append(head, list);
    return node;
  })];
}

/** Two buttons that move something within its list. */
function arrows<T>(items: readonly T[], index: number, store: (next: T[]) => Promise<unknown>): HTMLElement[] {
  const up = button('↑', () => store(moved(items, index, index - 1)), t('Nach oben', 'Move up'));
  up.disabled = index === 0;
  const down = button('↓', () => store(moved(items, index, index + 1)), t('Nach unten', 'Move down'));
  down.disabled = index === items.length - 1;
  return [up, down];
}

/** A click on the name shows the checks. */
function systemItem(block: Block, move: HTMLElement[], pause: HTMLElement): HTMLElement {
  const { key, system, entries } = block;
  const open = opened.has(key);
  const item = element('li', 'system');
  const chosen = entries.find((entry) => entry.symbol) ?? entries[0]!;
  const name = element('button', 'words');
  name.type = 'button';
  name.setAttribute('aria-expanded', String(open));
  name.append(element('strong', '', system), element('span', '', entries.map((entry) => entry.name).join(' · ')));
  name.addEventListener('click', () => {
    if (open) opened.delete(key);
    else opened.add(key);
    render();
  });
  item.append(picture(chosen.symbol, chosen.check.type), name, ...move, pause, button(t('Bearbeiten …', 'Edit …'), () => editSystem(block)));
  item.classList.toggle('paused', entries.every((entry) => entry.paused));
  return item;
}

function groupNames(): string[] {
  return [...new Set(view.config.entries.map((entry) => entry.group).filter(Boolean))];
}

function renameGroup(group: string): Promise<boolean> {
  const fields = new Fields();
  fields.text('group', 'Name', group, { required: true, hint: t('Mit dem Namen einer anderen Gruppe werden beide zu einer.', 'With the name of another group, both become one.') });
  fields.suggest('group', groupNames().filter((it) => it !== group));
  return formDialog(t('Gruppe', 'Group'), [fields.node], async () => {
    const name = fields.value('group');
    await save({ entries: view.config.entries.map((entry) => (entry.group === group ? { ...entry, group: name } : entry)) });
  });
}

function editSystem(block: Block): Promise<boolean> {
  const { entries, system, key } = block;
  const chosen = entries.find((entry) => entry.symbol) ?? entries[0]!;
  const fields = new Fields();
  fields.text('system', 'Name', system, { required: true });
  fields.text('group', t('Gruppe', 'Group'), chosen.group, { placeholder: t('z. B. Prod', 'e.g. Prod') });
  fields.suggest('group', groupNames());
  dashboardField(fields, entries.find((entry) => entry.dashboard)?.dashboard);
  const symbol = symbolChoice(chosen.symbol, chosen.check.type);
  return formDialog('System', [fields.node, symbol.node], async () => {
    const change = { group: fields.value('group'), system: fields.value('system'), symbol: symbol.value(), dashboard: fields.value('dashboard') };
    if (opened.has(key)) opened.add(systemKey(change.group, change.system));
    await save({ entries: changeSystem(view.config.entries, block, change) });
  });
}

function grafanaPanel(): HTMLElement[] {
  const { grafana, entries } = view.config;
  const edit = (instance: Grafana) => {
    const holder = `grafana:${instance.id}`;
    const fields = new Fields();
    fields.text('name', 'Name', instance.name, { required: true });
    fields.text('url', t('Adresse', 'Address'), instance.url, { required: true, type: 'url' });
    fields.text('token', 'Token', '', { ...secretOptions(view.secrets.includes(holder)) });
    const hint = element('small', '', t(
      'Lege in Grafana unter „Administration › Users and access › Service accounts“ ein Konto mit der Rolle „Viewer“ und ein Token dafür an.',
      'In Grafana, create an account with the role "Viewer" under "Administration › Users and access › Service accounts", and a token for it.',
    ));
    return formDialog('Grafana', [fields.node, hint], () => {
      const changed = { id: instance.id, name: fields.value('name'), url: fields.value('url') };
      const all = view.config.grafana;
      const known = all.some((it) => it.id === instance.id);
      const next = known ? all.map((it) => (it.id === instance.id ? changed : it)) : [...all, changed];
      const token = fields.value('token');
      return save({ grafana: next }, token ? { [holder]: token } : {});
    });
  };
  const add = button(t('Hinzufügen …', 'Add …'), () => edit({ id: crypto.randomUUID(), name: '', url: 'https://' }));
  add.className = 'primary';
  const bar = element('div', 'bar');
  bar.append(add);
  const list = element('ul', 'items');
  for (const instance of grafana) {
    const token = view.secrets.includes(`grafana:${instance.id}`) ? '' : ` · ${t('Token fehlt', 'token is missing')}`;
    list.append(listItem(
      instance.name, instance.url + token, button(t('Bearbeiten …', 'Edit …'), () => edit(instance)),
      removeButton(instance.name, async () => {
        if (entries.some(({ check }) => (check.type === 'grafana' || check.type === 'loki') && check.instance === instance.id)) {
          throw t(`Einträge verwenden „${instance.name}“ noch.`, `Entries still use "${instance.name}".`);
        }
        await save({ grafana: grafana.filter((it) => it !== instance) });
      }),
    ));
  }
  return [bar, grafana.length ? list : element('p', 'empty', t('Noch keine Instanz.', 'No instance yet.'))];
}
