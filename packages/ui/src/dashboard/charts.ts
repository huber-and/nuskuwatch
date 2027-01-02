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
import { dayAndTime, timeOfDay } from '../core/states';
import { element } from '../ui/dom';
import { lamp } from '../ui/lamp';
import type { Charts, Panel, Series } from '../platform/backend';
import { format, ticks } from './format';
import { log } from './log';

/** Lines and single values, drawn by hand: Grafana's own page would need a sign-in and a faster iPad. */

const HEIGHT = 158;
const LEFT = 64;
const RIGHT = 8;
const TOP = 8;
const BOTTOM = 20;
/** Of the whole page, between its margins. */
const PAGE = 992;

/** Which colour a line has. It keeps it while others come and go. */
export type Colours = Map<string, number>;

function assign(colours: Colours, names: readonly string[]): void {
  for (const name of colours.keys()) if (!names.includes(name)) colours.delete(name);
  for (const name of names) {
    if (colours.has(name)) continue;
    const taken = new Set(colours.values());
    colours.set(name, [1, 2, 3, 4, 5, 6, 7, 8].find((slot) => !taken.has(slot)) ?? 8);
  }
}

function svg(tag: string, attributes: Readonly<Record<string, string | number>>, text = ''): SVGElement {
  const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, String(value));
  node.textContent = text;
  return node;
}

/** One line, interrupted where values are missing. */
function path(points: Series['points'], step: number, x: (time: number) => number, y: (value: number) => number): string {
  let last = -Infinity;
  return points.map(([time, value]) => {
    const command = time - last > step * 1.5 ? 'M' : 'L';
    last = time;
    return `${command}${x(time).toFixed(1)} ${y(value).toFixed(1)}`;
  }).join('');
}

export function panel(it: Panel, { from, to }: Charts, colours: Colours, opened: Set<string>): HTMLElement {
  const node = element('figure', it.kind);
  // Narrower ones could not be read.
  const width = it.kind === 'stat' ? Math.max(4, it.width) : Math.max(8, it.width);
  node.style.gridColumn = `span ${width}`;
  node.append(element('figcaption', '', it.title));
  if (it.error !== null) node.append(element('p', 'error', it.error));
  if (it.rows.length) node.append(...log(it, opened));
  else if (it.series.length) node.append(...(it.kind === 'stat' ? stat(it) : lines(it, from, to, width, colours)));
  else if (it.error === null) node.append(element('p', 'none', it.kind === 'log' ? t('Keine Einträge in diesem Zeitraum', 'Nothing in this time') : t('Keine Daten', 'No data')));
  return node;
}

function lines(it: Panel, from: number, to: number, columns: number, colours: Colours): Element[] {
  const { series, unit, decimals, step } = it;
  assign(colours, series.map(({ name }) => name));
  const width = Math.round((PAGE * columns) / 24 - 34);
  const values = series.flatMap(({ points }) => points.map(([, value]) => value));
  let min = it.min ?? values.reduce((a, b) => Math.min(a, b));
  let max = Math.max(min, it.max ?? values.reduce((a, b) => Math.max(a, b)));
  if (max === min) {
    // A flat line needs room around it.
    const room = Math.abs(max) / 10 || 1;
    max += room;
    if (it.min === null && min !== 0) min -= room;
  }
  const scale = ticks(min, max, unit);
  const [low, high] = [scale[0]!, scale.at(-1)!];
  const x = (time: number) => LEFT + ((time - from) / (to - from)) * (width - LEFT - RIGHT);
  const y = (value: number) => TOP + (1 - (value - low) / (high - low)) * (HEIGHT - TOP - BOTTOM);

  const chart = svg('svg', { viewBox: `0 0 ${width} ${HEIGHT}`, role: 'img', 'aria-label': it.title });
  for (const tick of scale) {
    chart.append(
      svg('line', { class: 'grid', x1: LEFT, x2: width - RIGHT, y1: y(tick), y2: y(tick) }),
      svg('text', { x: LEFT - 7, y: y(tick) + 4, 'text-anchor': 'end' }, format(tick, unit)),
    );
  }
  const labels = width > 400 ? 5 : 3;
  for (let index = 0; index < labels; index++) {
    const time = from + ((to - from) * index) / (labels - 1);
    const anchor = index === 0 ? 'start' : index === labels - 1 ? 'end' : 'middle';
    chart.append(svg('text', { x: x(time), y: HEIGHT - 4, 'text-anchor': anchor }, when(time, to - from)));
  }
  for (const { name, points } of series) chart.append(svg('path', { class: `s${colours.get(name)!}`, d: path(points, step, x, y) }));
  const cursor = svg('line', { class: 'cursor', x1: 0, x2: 0, y1: TOP, y2: HEIGHT - BOTTOM, visibility: 'hidden' });
  chart.append(cursor);

  const legend = element('ul', 'legend');
  const shown = series.map(({ name, points }) => {
    const item = element('li');
    const value = element('span', 'value');
    item.append(element('i', `s${colours.get(name)!}`), element('span', 'name', name || it.title), value);
    legend.append(item);
    return { points, value };
  });
  const note = element('p', 'at');
  const clock = to - from < 86_400 ? timeOfDay : dayAndTime;
  /** The values at a time, or the last ones. */
  const show = (time?: number) => {
    for (const { points, value } of shown) {
      const point = time === undefined ? points.at(-1)! : points.reduce((a, b) => (Math.abs(b[0] - time) < Math.abs(a[0] - time) ? b : a));
      value.textContent = time === undefined || Math.abs(point[0] - time) <= step ? format(point[1], unit, decimals) : '–';
    }
    const more = it.more ? t(`${it.more} weitere nicht gezeigt`, `${it.more} more not shown`) : '';
    note.textContent = [time === undefined ? t('Zuletzt', 'Last') : t(`Um ${clock(time * 1000)}`, `At ${clock(time * 1000)}`), more].filter(Boolean).join(' · ');
    cursor.setAttribute('visibility', time === undefined ? 'hidden' : 'visible');
  };
  const point = (event: PointerEvent) => {
    const box = chart.getBoundingClientRect();
    const at = Math.min(width - RIGHT, Math.max(LEFT, ((event.clientX - box.left) / box.width) * width));
    cursor.setAttribute('x1', String(at));
    cursor.setAttribute('x2', String(at));
    show(from + ((at - LEFT) / (width - LEFT - RIGHT)) * (to - from));
  };
  chart.addEventListener('pointerdown', point);
  chart.addEventListener('pointermove', point);
  // A finger that is lifted leaves too, but then the values are to be read.
  chart.addEventListener('pointerleave', (event) => {
    if (event.pointerType === 'mouse') show();
  });
  show();
  return [chart, note, legend];
}

function when(time: number, span: number): string {
  if (span <= 2 * 86_400) return timeOfDay(time * 1000);
  return new Date(time * 1000).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' });
}

function reduced(points: Series['points'], calc: string): number {
  const values = points.map(([, value]) => value);
  switch (calc) {
    case 'max': return values.reduce((a, b) => Math.max(a, b));
    case 'min': return values.reduce((a, b) => Math.min(a, b));
    case 'mean': return values.reduce((a, b) => a + b, 0) / values.length;
    case 'sum': return values.reduce((a, b) => a + b, 0);
    case 'first': case 'firstNotNull': return values[0]!;
    default: return values.at(-1)!;
  }
}

/** What the colour of a threshold means here. Its own colours are not made for this background. */
export function judged(value: number, steps: Panel['steps']): 'warning' | 'down' | undefined {
  const reached = steps.filter((step) => step.value === null || value >= step.value).at(-1)?.color ?? '';
  if (/red/.test(reached)) return 'down';
  if (/orange|yellow/.test(reached)) return 'warning';
  return undefined;
}

function stat(it: Panel): Element[] {
  const list = element('ul', it.series.length === 1 ? 'single' : 'several');
  for (const { name, points } of it.series) {
    const value = reduced(points, it.calc);
    const state = judged(value, it.steps);
    const item = element('li', state ?? '');
    if (it.series.length > 1) item.append(element('span', 'name', name));
    const shown = element('strong', '', format(value, it.unit, it.decimals));
    if (state) shown.prepend(lamp(state));
    item.append(shown);
    list.append(item);
  }
  return [list];
}
