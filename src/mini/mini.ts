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

import { getCurrentWindow } from '@tauri-apps/api/window';
import { t } from '../core/i18n';
import { grouped, isProblem } from '../core/states';
import { call, on, type Status } from '../platform/backend';
import { element } from '../ui/dom';
import { lamp } from '../ui/lamp';

const content = document.getElementById('content')!;

function render({ entries, problem }: Status): void {
  const lines = grouped(entries).flatMap((group) => {
    const title = element('div', 'group');
    title.append(lamp(group.state), element('span', 'name', group.name || t('Allgemein', 'General')));
    const problems = group.entries.filter((entry) => isProblem(entry.state)).map((entry) => {
      const line = element('div', 'problem');
      line.title = entry.outcome?.message ?? '';
      line.append(lamp(entry.state), element('span', 'name', entry.name));
      return line;
    });
    return [title, ...problems];
  });
  if (problem || !lines.length) lines.push(element('div', 'group', problem ? t('Konfiguration ungültig', 'Invalid configuration') : t('Keine Einträge', 'No entries')));
  content.replaceChildren(...lines);
}

// Everything moves the window. Only a pointer that stays where it was is a click.
let start: { readonly x: number; readonly y: number } | undefined;
document.addEventListener('mousedown', ({ button, screenX, screenY }) => (start = button === 0 ? { x: screenX, y: screenY } : undefined));
document.addEventListener('mousemove', ({ screenX, screenY }) => {
  if (!start || Math.hypot(screenX - start.x, screenY - start.y) < 4) return;
  start = undefined;
  void getCurrentWindow().startDragging();
});
document.addEventListener('mouseup', () => {
  if (start) void call('show_popover');
  start = undefined;
});

await on('status', render);
render(await call('status'));
