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
import { dayAndTime, timeOfDay, type System } from '../core/states';
import { element } from '../ui/dom';
import { call, type Charts } from '../platform/backend';
import { panel, type Colours } from './charts';

/** How often the charts are asked for again until the dashboard has said it, in seconds. */
const REFRESH = 60;
/** What there is to choose from, in minutes. */
const SPANS = [15, 30, 60, 180, 360, 720, 1440, 2880, 10_080] as const;
const USUAL = SPANS.indexOf(60);
/** The way back is taken by itself when nobody touches the screen. */
const IDLE = 3 * 60_000;

function spanName(minutes: number): string {
  if (minutes < 60) return `${minutes} min`;
  return minutes <= 1440 ? `${minutes / 60} h` : t(`${minutes / 1440} Tage`, `${minutes / 1440} days`);
}

export interface Closer {
  readonly node: HTMLElement;
  /** Asks again before it is time. */
  reload(): void;
  close(): void;
}

/**
 * A closer look at a system: the charts of its Grafana dashboard. `id` is the entry that names it.
 * `back` leads to the overview, where both share a window. `elsewhere` makes a button that shows the same seconds somewhere else.
 */
export function closer(system: Pick<System, 'group' | 'name'>, id: string, back?: () => void, elsewhere?: (span: () => number) => HTMLElement): Closer {
  const node = element('section', 'closer');
  const bar = element('div', 'bar');
  if (back) {
    const leave = element('button', '', t('‹ Übersicht', '‹ Overview'));
    leave.type = 'button';
    leave.addEventListener('click', back);
    bar.append(leave);
  }
  const note = element('p', '', t('Wird geladen …', 'Loading …'));
  const words = element('div', 'words');
  words.append(element('h2', '', [system.group, system.name].filter(Boolean).join(' › ')), note);
  const less = element('button', '', '−');
  const more = element('button', '', '+');
  const span = element('output');
  const choose = (index: number) => {
    chosen = index;
    span.textContent = spanName(SPANS[chosen]!);
    less.disabled = chosen === 0;
    more.disabled = chosen === SPANS.length - 1;
  };
  for (const [control, label, step] of [[less, t('Kürzerer Zeitraum', 'Shorter time'), -1], [more, t('Längerer Zeitraum', 'Longer time'), 1]] as const) {
    control.type = 'button';
    control.setAttribute('aria-label', label);
    control.addEventListener('click', () => {
      choose(chosen + step);
      void load();
    });
  }
  bar.append(words, ...(elsewhere ? [elsewhere(() => SPANS[chosen]! * 60)] : []), less, span, more);
  const panels = element('div', 'panels');
  node.append(bar, panels);

  const colours = new Map<string, Colours>();
  const opened = new Set<string>();
  let open = true;
  let next: ReturnType<typeof setTimeout> | undefined;
  let refresh = REFRESH;
  let chosen = USUAL;
  /** Only the last question counts. */
  let run = 0;
  const draw = (charts: Charts) => {
    panels.replaceChildren(...charts.panels.map((it, index) => {
      const key = `${index} ${it.title}`;
      const known = colours.get(key) ?? new Map<string, number>();
      colours.set(key, known);
      return panel(it, charts, known, opened);
    }));
    const missing = charts.skipped.length ? t(`nicht darstellbar: ${charts.skipped.join(', ')}`, `cannot be shown: ${charts.skipped.join(', ')}`) : '';
    const clock = charts.to - charts.from < 86_400 ? timeOfDay : dayAndTime;
    note.className = '';
    note.textContent = [charts.title, `${clock(charts.from * 1000)}–${clock(charts.to * 1000)}`, missing].filter(Boolean).join(' · ');
  };
  const load = async () => {
    clearTimeout(next);
    // A window nobody sees asks for nothing.
    if (document.hidden) return;
    const mine = ++run;
    try {
      const charts = await call('dashboard', { id, span: SPANS[chosen]! * 60 });
      if (!open || mine !== run) return;
      refresh = charts.refresh;
      draw(charts);
    } catch (error) {
      if (!open || mine !== run) return;
      // What was there stays, with its time.
      note.className = 'error';
      note.textContent = String(error);
    }
    next = setTimeout(() => void load(), refresh * 1000);
  };
  choose(USUAL);
  void load();

  const seen = () => void load();
  document.addEventListener('visibilitychange', seen);
  let idle: ReturnType<typeof setTimeout> | undefined;
  const touched = () => {
    clearTimeout(idle);
    if (back) idle = setTimeout(back, IDLE);
  };
  touched();
  const signs = ['pointerdown', 'scroll'] as const;
  for (const sign of signs) document.addEventListener(sign, touched, { passive: true });
  return {
    node,
    reload: () => void load(),
    close: () => {
      open = false;
      clearTimeout(next);
      clearTimeout(idle);
      document.removeEventListener('visibilitychange', seen);
      for (const sign of signs) document.removeEventListener(sign, touched);
    },
  };
}
