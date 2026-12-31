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

import { t } from '@nuskuwatch/ui/core/i18n';
import { element } from '@nuskuwatch/ui/ui/dom';
import { lamp } from '@nuskuwatch/ui/ui/lamp';
import type { Panel, Row } from '../platform/backend';

/** What a level means here. */
export function weight(level: string): 'warning' | 'down' | undefined {
  if (/^(err|fatal|crit|alert|emerg|severe|panic)/i.test(level)) return 'down';
  return /^warn/i.test(level) ? 'warning' : undefined;
}

function moment(time: number): string {
  const date = new Date(time);
  const clock = date.toLocaleTimeString();
  if (date.toDateString() === new Date().toDateString()) return clock;
  return `${date.toLocaleDateString(undefined, { day: '2-digit', month: '2-digit' })} ${clock}`;
}

/** The lines of a log. `opened` remembers which of them are unfolded while they are drawn again. */
export function log(it: Panel, opened: Set<string>): Element[] {
  const services = new Set(it.rows.map(({ service }) => service)).size > 1;
  const list = element('ul', 'rows');
  for (const row of it.rows) {
    const item = element('li');
    item.append(row.detail ? unfolding(row, services, opened) : line('div', row, services));
    list.append(item);
  }
  if (!it.more) return [list];
  return [list, element('p', 'at', t(`Nur die neuesten ${it.rows.length} Zeilen`, `Only the newest ${it.rows.length} lines`))];
}

function line(tag: 'div' | 'summary', row: Row, services: boolean): HTMLElement {
  const node = element(tag, 'row');
  const level = element('span', 'level', row.level.toUpperCase());
  const state = weight(row.level);
  if (state) level.prepend(lamp(state));
  node.append(element('time', '', moment(row.time)), level);
  if (services) node.append(element('span', 'service', row.service));
  node.append(element('span', 'message', row.message));
  return node;
}

function unfolding(row: Row, services: boolean, opened: Set<string>): HTMLElement {
  const node = element('details');
  const key = `${row.time} ${row.service} ${row.message}`;
  node.open = opened.has(key);
  node.addEventListener('toggle', () => {
    if (node.open) opened.add(key);
    else opened.delete(key);
  });
  node.append(line('summary', row, services), element('pre', '', row.detail));
  return node;
}
