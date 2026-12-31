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
import { timeOfDay, type System } from '@nuskuwatch/ui/core/states';
import { element } from '@nuskuwatch/ui/ui/dom';
import { call, type Charts } from '../platform/backend';
import { panel, type Colours } from './charts';

/** How often the charts are asked for again. */
const REFRESH = 60_000;
/** The overview comes back by itself when nobody touches the screen. */
const IDLE = 3 * 60_000;

export interface Closer {
  readonly node: HTMLElement;
  /** Asks again before it is time. */
  reload(): void;
  close(): void;
}

/** A closer look at a system: the charts of its Grafana dashboard. `id` is the entry that names it. */
export function closer(system: System, id: string, back: () => void): Closer {
  const node = element('section', 'closer');
  const bar = element('div', 'bar');
  const leave = element('button', '', t('‹ Übersicht', '‹ Overview'));
  leave.type = 'button';
  leave.addEventListener('click', back);
  const note = element('p', '', t('Wird geladen …', 'Loading …'));
  const words = element('div', 'words');
  words.append(element('h2', '', [system.group, system.name].filter(Boolean).join(' › ')), note);
  bar.append(leave, words);
  const panels = element('div', 'panels');
  node.append(bar, panels);

  const colours = new Map<string, Colours>();
  let open = true;
  let next: ReturnType<typeof setTimeout> | undefined;
  let loading = false;
  const draw = (charts: Charts) => {
    panels.replaceChildren(...charts.panels.map((it, index) => {
      const key = `${index} ${it.title}`;
      const known = colours.get(key) ?? new Map<string, number>();
      colours.set(key, known);
      return panel(it, charts, known);
    }));
    const missing = charts.skipped.length ? t(`nicht darstellbar: ${charts.skipped.join(', ')}`, `cannot be shown: ${charts.skipped.join(', ')}`) : '';
    note.className = '';
    note.textContent = [charts.title, `${timeOfDay(charts.from * 1000)}–${timeOfDay(charts.to * 1000)}`, missing].filter(Boolean).join(' · ');
  };
  const load = async () => {
    if (loading) return;
    loading = true;
    clearTimeout(next);
    try {
      const charts = await call('dashboard', { id });
      if (open) draw(charts);
    } catch (error) {
      // What was there stays, with its time.
      note.className = 'error';
      note.textContent = String(error);
    }
    loading = false;
    if (open) next = setTimeout(() => void load(), REFRESH);
  };
  void load();

  let idle = setTimeout(back, IDLE);
  const touched = () => {
    clearTimeout(idle);
    idle = setTimeout(back, IDLE);
  };
  const signs = ['pointerdown', 'scroll'] as const;
  for (const sign of signs) document.addEventListener(sign, touched, { passive: true });
  return {
    node,
    reload: () => void load(),
    close: () => {
      open = false;
      clearTimeout(next);
      clearTimeout(idle);
      for (const sign of signs) document.removeEventListener(sign, touched);
    },
  };
}
