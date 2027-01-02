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
import type { Kind } from '@nuskuwatch/ui/platform/backend';
import { KIND_LABELS } from '@nuskuwatch/ui/settings/checks';
import { about, button, complain, open, run, saveSettings, settingsForm, view } from '@nuskuwatch/ui/settings/page';
import { element } from '@nuskuwatch/ui/ui/dom';
import { Fields } from '@nuskuwatch/ui/ui/form';
import { call, on, type Updates } from '../platform/backend';
import { installHint, installLabel, updateText } from '../ui/updates';

let updates: Updates | undefined;
/** The user has just looked. */
let upToDate = false;
let general: Fields | undefined;
/** Switched in the menu or here. */
let startsAtLogin = false;
const versionBar = element('div', 'bar version');
versionBar.setAttribute('role', 'status');

function generalPanel(): HTMLElement[] {
  const { settings } = view.config;
  const { supported } = updates!;
  const found = t('wird gesucht', 'found by itself');
  const fields = new Fields();
  general = fields;
  fields.choice('language', t('Sprache', 'Language'), settings.language, { system: t('Wie das System', 'Like the system'), de: 'Deutsch', en: 'English' });
  fields.number('interval', t('Intervall in Sekunden', 'Interval in seconds'), settings.interval, 10, 86400);
  fields.number('failures', t('Fehlversuche bis zur Störung', 'Failures until something is down'), settings.failures, 1, 20);
  fields.number('hold', t('Logfunde zeigen für Minuten', 'Show log findings for minutes'), settings.hold || undefined, 1, 10080, {
    optional: true, placeholder: t('bis zur Bestätigung', 'until confirmed'),
  });
  fields.tick('notifications', t('Ausfall und Erholung melden', 'Notify about failures and recoveries'), settings.notifications);
  fields.tick('autostart', t('Bei der Anmeldung starten', 'Start at login'), startsAtLogin);
  fields.tick('remote', t('Mit NuskuBoard auf dem iPad verbinden', 'Connect with NuskuBoard on the iPad'), settings.remote);
  if (supported) fields.tick('updateCheck', t('Täglich nach neuen Versionen suchen', 'Look for new versions every day'), settings.updateCheck === 'on');
  fields.text('kubectl', 'kubectl', settings.kubectl, { placeholder: found });
  fields.text('kubeconfig', 'kubeconfig', settings.kubeconfig, { placeholder: '~/.kube/config' });
  fields.text('nabuedit', 'NabuEdit', settings.nabuedit, { placeholder: found });
  const form = settingsForm(fields, async () => {
    if (fields.changed('autostart')) await call('set_autostart', { on: fields.ticked('autostart') });
    await saveSettings(fields, {
      language: () => fields.value('language'),
      interval: () => fields.numberOf('interval')!,
      failures: () => fields.numberOf('failures')!,
      notifications: () => fields.ticked('notifications'),
      hold: () => fields.numberOf('hold') ?? 0,
      // Saving something else is no answer to the question.
      updateCheck: () => (fields.ticked('updateCheck') ? 'on' : 'off'),
      kubectl: () => fields.value('kubectl'),
      kubeconfig: () => fields.value('kubeconfig'),
      nabuedit: () => fields.value('nabuedit'),
      remote: () => fields.ticked('remote'),
    });
    if ((await call('language')) !== locale()) location.reload();
  });
  showUpdates(updates!);
  const pairing = element('div', 'pairing');
  // Without `run`, which would take away what was just said.
  if (settings.remote) showPairing(pairing).catch(complain);
  return [form, pairing, versionBar, ...about()];
}

/** What to type into NuskuBoard once. */
async function showPairing(node: HTMLElement): Promise<void> {
  const pairing = await call('pairing');
  if (!pairing) return;
  const list = element('dl');
  list.append(element('dt', '', t('Computer', 'Computer')), element('dd', '', pairing.host), element('dt', '', 'Code'), element('dd', '', pairing.code));
  const renew = button(t('Neuer Code', 'New code'), async () => {
    await call('renew_pairing');
    await showPairing(node);
  });
  node.replaceChildren(
    element('p', '', t(
      'Trage das in NuskuBoard unter „Allgemein“ ein. Beide Geräte müssen im selben Netz sein. Dann prüft NuskuBoard für diesen Computer mit, beide haben dieselben Einträge, und das iPad kann hier Seiten öffnen.',
      'Enter this in NuskuBoard under "General". Both devices have to be in the same network. Then NuskuBoard also checks for this computer, both have the same entries, and the iPad can open pages here.',
    )),
    list, renew,
  );
}

function showUpdates(next: Updates): void {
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
  startsAtLogin = next;
  general?.tickFrom('autostart', next);
});
updates = await call('updates');
startsAtLogin = (await call('load_config')).autostart;

await open(Object.keys(KIND_LABELS) as Kind[], [{ title: t('Allgemein', 'General'), build: generalPanel }]);
