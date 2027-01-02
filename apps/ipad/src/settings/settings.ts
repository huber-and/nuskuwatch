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

import { locale, t } from '@nuskuwatch/ui/core/i18n';
import { secretOptions } from '@nuskuwatch/ui/settings/entry-dialog';
import { button, load, open, run, save, view } from '@nuskuwatch/ui/settings/page';
import { element } from '@nuskuwatch/ui/ui/dom';
import { Fields } from '@nuskuwatch/ui/ui/form';
import { call } from '../platform/backend';

/** Takes over the file of NuskuWatch. The tokens are not in it and have to be entered here once. */
function importPanel(): HTMLElement[] {
  const file = element('input');
  file.type = 'file';
  file.accept = '.json,application/json';
  file.hidden = true;
  const done = element('p', 'import-result');
  done.setAttribute('role', 'status');
  file.addEventListener('change', () => void run(async () => {
    const [chosen] = file.files!;
    if (!chosen) return;
    done.textContent = '';
    try {
      await call('import_config', { text: await chosen.text() });
    } finally {
      // Otherwise the same file could not be chosen again after it was corrected.
      file.value = '';
    }
    if ((await call('language')) !== locale()) return location.reload();
    await load();
    const missing = view.config.grafana.filter(({ id }) => !view.secrets.includes(`grafana:${id}`)).map(({ name }) => name);
    // `load` has drawn everything anew.
    document.querySelector('.import-result')!.textContent = t(`${view.config.entries.length} Einträge geladen.`, `${view.config.entries.length} entries loaded.`)
      + (missing.length ? ` ${t(`Unter „Grafana“ fehlt noch das Token für: ${missing.join(', ')}.`, `Still missing under "Grafana": the token for ${missing.join(', ')}.`)}` : '');
  }));
  const choose = button(t('Datei auswählen …', 'Choose a file …'), async () => {
    if (view.config.entries.length && !confirmed(choose)) return;
    file.click();
  });
  choose.className = 'primary';
  const bar = element('div', 'bar');
  bar.append(choose, file);
  return [
    element('p', '', t('Übernimmt die Einträge von NuskuWatch. Schicke dessen config.json per AirDrop auf dieses iPad, sichere sie in „Dateien“ und wähle sie hier aus. Wo sie liegt, steht in NuskuWatch unter „Allgemein“.', 'Takes over the entries of NuskuWatch. Send its config.json to this iPad with AirDrop, save it in "Files" and choose it here. NuskuWatch shows where it is under "General".')),
    element('small', '', t('Die Einträge auf diesem iPad werden dabei ersetzt. Tokens und Passwörter sind nicht in der Datei.', 'This replaces the entries on this iPad. Tokens and passwords are not in the file.')),
    bar, done,
  ];
}

/** A second tap agrees to replace what is there. */
function confirmed(node: HTMLButtonElement): boolean {
  if (node.classList.contains('sure')) return true;
  node.className = 'sure';
  node.textContent = t('Einträge ersetzen?', 'Replace the entries?');
  return false;
}

function generalPanel(): HTMLElement[] {
  const { settings } = view.config;
  const fields = new Fields();
  fields.choice('language', t('Sprache', 'Language'), settings.language, { system: t('Wie das System', 'Like the system'), de: 'Deutsch', en: 'English' });
  fields.number('interval', t('Intervall in Sekunden', 'Interval in seconds'), settings.interval, 10, 86400);
  fields.number('failures', t('Fehlversuche bis zur Störung', 'Failures until something is down'), settings.failures, 1, 20);
  fields.number('hold', t('Logfunde zeigen für Minuten', 'Show log findings for minutes'), settings.hold || undefined, 1, 10080, {
    optional: true, placeholder: t('bis zur Bestätigung', 'until confirmed'),
  });
  fields.number('rotate', t('Gruppe wechseln nach Sekunden', 'Next group after seconds'), settings.rotate || undefined, 5, 3600, { optional: true, placeholder: t('nie', 'never') });
  fields.text('computer', t('Computer zum Öffnen von Seiten', 'Computer to open pages on'), settings.computer, {
    placeholder: 'mac.local', hint: t('Name und Code zeigt NuskuWatch dort unter „Allgemein“.', 'NuskuWatch shows the name and the code there under "General".'),
  });
  fields.text('code', t('Code des Computers', 'Code of the computer'), '', { ...secretOptions(view.secrets.includes('computer')), type: 'text' });
  const form = element('form');
  const bar = element('div', 'bar');
  bar.append(element('button', 'primary', t('Sichern', 'Save')));
  form.append(fields.node, bar);
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    void run(async () => {
      await save({ settings: { ...settings, language: fields.value('language'), interval: fields.numberOf('interval')!, failures: fields.numberOf('failures')!, rotate: fields.numberOf('rotate') ?? 0, hold: fields.numberOf('hold') ?? 0, computer: fields.value('computer') } }, fields.value('code') ? { computer: fields.value('code') } : {});
      if ((await call('language')) !== locale()) location.reload();
    });
  });
  return [form];
}

const back = element('a', 'back', '‹ Dashboard');
back.href = 'index.html';
document.body.prepend(back);
void call('keep_awake', { on: false });
await open(['http', 'tcp', 'tls', 'grafana', 'loki'], [
  { title: t('Allgemein', 'General'), build: generalPanel },
  { title: t('Konfiguration laden', 'Load configuration'), build: importPanel },
]);
