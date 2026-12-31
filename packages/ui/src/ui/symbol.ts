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

import activity from '@tabler/icons/outline/activity.svg?raw';
import antenna from '@tabler/icons/outline/antenna.svg?raw';
import api from '@tabler/icons/outline/api.svg?raw';
import arrowsExchange from '@tabler/icons/outline/arrows-exchange.svg?raw';
import bell from '@tabler/icons/outline/bell.svg?raw';
import buildingFactory from '@tabler/icons/outline/building-factory.svg?raw';
import car from '@tabler/icons/outline/car.svg?raw';
import certificate from '@tabler/icons/outline/certificate.svg?raw';
import chartLine from '@tabler/icons/outline/chart-line.svg?raw';
import cloud from '@tabler/icons/outline/cloud.svg?raw';
import cpu from '@tabler/icons/outline/cpu.svg?raw';
import database from '@tabler/icons/outline/database.svg?raw';
import fileText from '@tabler/icons/outline/file-text.svg?raw';
import flask from '@tabler/icons/outline/flask.svg?raw';
import key from '@tabler/icons/outline/key.svg?raw';
import layoutDashboard from '@tabler/icons/outline/layout-dashboard.svg?raw';
import lifebuoy from '@tabler/icons/outline/lifebuoy.svg?raw';
import mail from '@tabler/icons/outline/mail.svg?raw';
import packages from '@tabler/icons/outline/packages.svg?raw';
import plugConnected from '@tabler/icons/outline/plug-connected.svg?raw';
import printer from '@tabler/icons/outline/printer.svg?raw';
import robot from '@tabler/icons/outline/robot.svg?raw';
import route from '@tabler/icons/outline/route.svg?raw';
import router from '@tabler/icons/outline/router.svg?raw';
import scan from '@tabler/icons/outline/scan.svg?raw';
import server from '@tabler/icons/outline/server.svg?raw';
import shieldLock from '@tabler/icons/outline/shield-lock.svg?raw';
import shoppingCart from '@tabler/icons/outline/shopping-cart.svg?raw';
import terminal2 from '@tabler/icons/outline/terminal-2.svg?raw';
import users from '@tabler/icons/outline/users.svg?raw';
import world from '@tabler/icons/outline/world.svg?raw';
import { t } from '../core/i18n';
import { STATE_LABELS, type System } from '../core/states';
import type { EntryStatus, Kind, State } from '../platform/backend';
import { element } from './dom';
import { lamp } from './lamp';

/** What can be chosen, with its name. The keys are in the configuration. */
export const SYMBOLS: Readonly<Record<string, { readonly label: string; readonly svg: string }>> = {
  world: { label: t('Webseite', 'Website'), svg: world },
  key: { label: t('Anmeldung', 'Sign-in'), svg: key },
  users: { label: t('Kunden', 'Customers'), svg: users },
  'layout-dashboard': { label: 'Portal', svg: layoutDashboard },
  'chart-line': { label: t('Auswertung', 'Analytics'), svg: chartLine },
  'terminal-2': { label: t('Konsole', 'Console'), svg: terminal2 },
  api: { label: t('Schnittstelle', 'Interface'), svg: api },
  route: { label: 'Gateway', svg: route },
  'arrows-exchange': { label: t('Nachrichten', 'Messages'), svg: arrowsExchange },
  antenna: { label: t('Funk und MQTT', 'Radio and MQTT'), svg: antenna },
  'plug-connected': { label: t('Verbindung', 'Connection'), svg: plugConnected },
  activity: { label: t('Erreichbarkeit', 'Reachability'), svg: activity },
  server: { label: 'Server', svg: server },
  database: { label: t('Datenbank', 'Database'), svg: database },
  packages: { label: t('Container', 'Containers'), svg: packages },
  cloud: { label: 'Cloud', svg: cloud },
  router: { label: t('Netzwerk', 'Network'), svg: router },
  cpu: { label: t('Gerät', 'Device'), svg: cpu },
  'building-factory': { label: t('Werk', 'Factory'), svg: buildingFactory },
  car: { label: t('Fahrzeug', 'Vehicle'), svg: car },
  scan: { label: t('Scannen', 'Scanning'), svg: scan },
  robot: { label: t('KI', 'AI'), svg: robot },
  printer: { label: t('Drucker', 'Printer'), svg: printer },
  'shopping-cart': { label: t('Bestellung', 'Order'), svg: shoppingCart },
  mail: { label: t('E-Mail', 'Mail'), svg: mail },
  lifebuoy: { label: t('Hilfe', 'Help'), svg: lifebuoy },
  flask: { label: 'Test', svg: flask },
  certificate: { label: t('Zertifikat', 'Certificate'), svg: certificate },
  'shield-lock': { label: t('Sicherheit', 'Security'), svg: shieldLock },
  'file-text': { label: 'Log', svg: fileText },
  bell: { label: t('Alarm', 'Alert'), svg: bell },
};

const OF_KIND: Readonly<Record<Kind, string>> = {
  http: 'world', tcp: 'plug-connected', tls: 'certificate', ping: 'activity', workloads: 'packages', grafana: 'bell', loki: 'file-text',
};

/** A name that is not known, such as from a newer version, counts as none. */
export function picture(symbol: string | undefined, kind: Kind): HTMLElement {
  const known = symbol && Object.hasOwn(SYMBOLS, symbol) ? symbol : OF_KIND[kind];
  return icon(SYMBOLS[known]!.svg);
}

/** Only for the files of `@tabler/icons`. What it means has to be said elsewhere. */
export function icon(svg: string): HTMLElement {
  const node = element('span', 'picture');
  node.innerHTML = svg.replace(/>\s+</g, '><').trim();
  node.firstElementChild!.setAttribute('aria-hidden', 'true');
  return node;
}

/** What an entry is about, in the colour of its state. Anything but "ok" also has the shape of the lamp, to be told without colours. */
export function symbol({ symbol: name, kind, off }: Pick<EntryStatus, 'symbol' | 'kind'> & { off?: boolean }, state: State): HTMLElement {
  const node = picture(name, kind);
  node.classList.add('symbol', state);
  node.classList.toggle('off', Boolean(off) && state === 'ok');
  if (state === 'ok') {
    node.setAttribute('role', 'img');
    node.setAttribute('aria-label', off ? t('Abgeschaltet', 'Turned off') : STATE_LABELS.ok);
  } else {
    node.append(lamp(state));
  }
  return node;
}

/** That of the first check with a chosen one. */
export function systemSymbol({ entries, state }: System): HTMLElement {
  const { symbol: name, kind } = entries.find((entry) => entry.symbol) ?? entries[0]!;
  return symbol({ symbol: name, kind, off: entries.every((entry) => entry.off) }, state);
}

/** The symbols to choose from. The first one leaves it to the kind. */
export function symbolChoice(chosen: string | undefined, kind: Kind): { node: HTMLElement; value(): string } {
  const node = element('fieldset', 'symbols');
  node.append(element('legend', '', t('Symbol', 'Symbol')));
  const current = chosen && Object.hasOwn(SYMBOLS, chosen) ? chosen : '';
  const automatic = t('Wie die Art der Prüfung', 'Like the kind of check');
  for (const [name, label] of [['', automatic] as const, ...Object.entries(SYMBOLS).map(([key, it]) => [key, it.label] as const)]) {
    const option = element('label');
    option.title = label;
    const radio = element('input');
    radio.type = 'radio';
    radio.name = 'symbol';
    radio.value = name;
    radio.checked = name === current;
    radio.setAttribute('aria-label', label);
    option.append(radio, picture(name, kind));
    if (!name) option.append(t('Standard', 'Default'));
    node.append(option);
  }
  return { node, value: () => node.querySelector<HTMLInputElement>('input:checked')!.value };
}
