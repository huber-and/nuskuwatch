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

import { locale, t } from '../core/i18n';
import { call, on, type Config, type ConfigView, type Entry, type Grafana, type Kind, type Updates } from '../platform/backend';
import { element } from '../ui/dom';
import { Fields, formDialog } from '../ui/form';
import { installHint, installLabel, updateText } from '../ui/updates';
import { KIND_LABELS, newCheck, summary } from './checks';
import { editEntry, secretOptions } from './entry-dialog';

const content = document.getElementById('content')!;
const notice = element('p', 'notice');
notice.setAttribute('role', 'alert');
notice.hidden = true;

let view: ConfigView;
let panel = 0;
let updates: Updates | undefined;
/** The user has just looked. */
let upToDate = false;
let autostart: HTMLInputElement | undefined;
const versionBar = element('div', 'bar version');
versionBar.setAttribute('role', 'status');

const PANELS: ReadonlyArray<{ readonly title: string; readonly build: () => HTMLElement[] }> = [
  { title: t('Einträge', 'Entries'), build: entriesPanel },
  { title: 'Grafana', build: grafanaPanel },
  { title: t('Allgemein', 'General'), build: generalPanel },
];

async function save(change: Partial<Config>, secrets: Readonly<Record<string, string>> = {}): Promise<void> {
  await call('save_config', { config: { ...view.config, ...change }, secrets });
  await load();
}

async function load(): Promise<void> {
  view = await call('load_config');
  render();
}

/** For actions without a dialog that could show the error. */
async function run(action: () => Promise<unknown>): Promise<void> {
  notice.hidden = true;
  try {
    await action();
  } catch (error) {
    notice.textContent = String(error);
    notice.hidden = false;
  }
}

function button(text: string, action: () => Promise<unknown>, title = ''): HTMLButtonElement {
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
  PANELS.forEach(({ title }, index) => {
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
  body.append(notice, ...PANELS[panel]!.build());
  content.replaceChildren(tabs, body);
}

function moved<T>(items: readonly T[], from: number, to: number): T[] {
  const copy = [...items];
  copy.splice(to, 0, ...copy.splice(from, 1));
  return copy;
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

function entriesPanel(): HTMLElement[] {
  const { config } = view;
  const { entries } = config;
  const edit = (entry: Entry) => editEntry(entry, config, view.secrets.includes(`check:${entry.id}`), (changed, secret) => {
    const known = entries.some((it) => it.id === changed.id);
    const next = known ? entries.map((it) => (it.id === changed.id ? changed : it)) : [...entries, changed];
    return save({ entries: next }, secret ? { [`check:${changed.id}`]: secret } : {});
  });

  const kind = element('select');
  kind.setAttribute('aria-label', t('Art', 'Kind'));
  for (const [value, label] of Object.entries(KIND_LABELS)) kind.add(new Option(label, value));
  const add = button(t('Hinzufügen …', 'Add …'), async () => {
    if (['grafana', 'loki'].includes(kind.value) && !config.grafana.length) {
      throw t('Lege zuerst unter „Grafana“ eine Instanz an.', 'First add an instance under "Grafana".');
    }
    await edit({ id: crypto.randomUUID(), name: '', group: entries.at(-1)?.group ?? '', paused: false, link: '', check: newCheck(kind.value as Kind), ...(kind.value === 'loki' ? { interval: 300 } : {}) });
  });
  add.className = 'primary';
  const bar = element('div', 'bar');
  bar.append(kind, add);

  const list = element('ul', 'items');
  const instanceName = (id: string) => config.grafana.find((it) => it.id === id)?.name ?? '?';
  entries.forEach((entry, index) => {
    const up = button('↑', () => save({ entries: moved(entries, index, index - 1) }), t('Nach oben', 'Move up'));
    up.disabled = index === 0;
    const down = button('↓', () => save({ entries: moved(entries, index, index + 1) }), t('Nach unten', 'Move down'));
    down.disabled = index === entries.length - 1;
    const pause = button(entry.paused ? '▶' : '⏸', () => save({ entries: entries.map((it) => (it === entry ? { ...it, paused: !it.paused } : it)) }), entry.paused ? t('Fortsetzen', 'Resume') : t('Pausieren', 'Pause'));
    const text = `${KIND_LABELS[entry.check.type]} · ${summary(entry.check, instanceName)}`;
    const item = listItem(
      entry.group ? `${entry.group} › ${entry.name}` : entry.name, text, up, down, pause,
      button(t('Bearbeiten …', 'Edit …'), () => edit(entry)),
      removeButton(entry.name, () => save({ entries: entries.filter((it) => it !== entry) })),
    );
    item.classList.toggle('paused', entry.paused);
    list.append(item);
  });
  return [bar, entries.length ? list : element('p', 'empty', t('Wähle eine Art und füge den ersten Eintrag hinzu.', 'Choose a kind and add the first entry.'))];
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
      const known = grafana.some((it) => it.id === instance.id);
      const next = known ? grafana.map((it) => (it.id === instance.id ? changed : it)) : [...grafana, changed];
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

function generalPanel(): HTMLElement[] {
  const { settings } = view.config;
  const { supported } = updates!;
  const found = t('wird gesucht', 'found by itself');
  const fields = new Fields();
  fields.choice('language', t('Sprache', 'Language'), settings.language, { system: t('Wie das System', 'Like the system'), de: 'Deutsch', en: 'English' });
  fields.number('interval', t('Intervall in Sekunden', 'Interval in seconds'), settings.interval, 10, 86400);
  fields.number('failures', t('Fehlversuche bis zur Störung', 'Failures until something is down'), settings.failures, 1, 20);
  fields.tick('notifications', t('Ausfall und Erholung melden', 'Notify about failures and recoveries'), settings.notifications);
  autostart = fields.tick('autostart', t('Bei der Anmeldung starten', 'Start at login'), view.autostart);
  if (supported) fields.tick('updates', t('Täglich nach neuen Versionen suchen', 'Look for new versions every day'), settings.updateCheck === 'on');
  fields.text('kubectl', 'kubectl', settings.kubectl, { placeholder: found });
  fields.text('kubeconfig', 'kubeconfig', settings.kubeconfig, { placeholder: '~/.kube/config' });
  fields.text('nabuedit', 'NabuEdit', settings.nabuedit, { placeholder: found });
  const updateCheck = () => {
    if (supported && fields.ticked('updates')) return 'on';
    // Saving something else is no answer to the question.
    return settings.updateCheck === 'on' && supported ? 'off' : settings.updateCheck;
  };
  const form = element('form');
  const submit = element('button', 'primary', t('Sichern', 'Save'));
  const bar = element('div', 'bar');
  bar.append(submit);
  form.append(fields.node, bar);
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    void run(async () => {
      await call('set_autostart', { on: fields.ticked('autostart') });
      await save({
        settings: {
          language: fields.value('language'),
          interval: fields.numberOf('interval')!,
          failures: fields.numberOf('failures')!,
          notifications: fields.ticked('notifications'),
          updateCheck: updateCheck(),
          kubectl: fields.value('kubectl'),
          kubeconfig: fields.value('kubeconfig'),
          nabuedit: fields.value('nabuedit'),
        },
      });
      if ((await call('language')) !== locale()) location.reload();
    });
  });
  showUpdates(updates!);
  return [form, versionBar, element('p', 'path', view.path)];
}

function showUpdates(next: Updates): void {
  // Answered in the list meanwhile. Saving the old settings would undo that.
  if (updates?.ask && !next.ask) void run(load);
  updates = next;
  versionBar.hidden = !next.supported;
  const text = updateText(next) ?? (upToDate && !next.step
    ? t(`NuskuWatch ${next.current} ist aktuell.`, `NuskuWatch ${next.current} is up to date.`)
    : `NuskuWatch ${next.current}`);
  const button = element('button', '', next.version ? installLabel() : t('Nach Updates suchen', 'Check for updates'));
  button.type = 'button';
  button.title = next.version ? installHint() : '';
  button.disabled = next.step !== null;
  button.addEventListener('click', () => void run(next.version ? () => call('install_update') : checkUpdates));
  versionBar.replaceChildren(element('span', '', text), button);
}

async function checkUpdates(): Promise<void> {
  upToDate = false;
  await call('check_updates');
  upToDate = true;
  showUpdates(await call('updates'));
}

await on('updates', showUpdates);
await on('autostart', (next) => {
  view = { ...view, autostart: next };
  if (autostart) autostart.checked = next;
});
updates = await call('updates');

await load();
