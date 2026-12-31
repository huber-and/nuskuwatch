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

import type { Charts, Panel } from '../src/platform/backend';

// A dashboard to look at without a Grafana, for both apps.

/** Something that goes up and down, the same every time. */
function wave(name: string, height: number, phase: number, gap = false): Panel['series'][number] {
  const now = Math.floor(Date.now() / 1000);
  const points = Array.from({ length: 200 }, (_, index) => [now - (199 - index) * 108, height * (1 + 0.6 * Math.sin(index / 17 + phase) + 0.2 * Math.sin(index / 3 + phase))] as const);
  return { name, points: gap ? points.filter((_, index) => index < 90 || index > 110) : points };
}

function chart(title: string, kind: Panel['kind'], width: number, unit: string, series: Panel['series'], more: Partial<Panel> = {}): Panel {
  return { title, kind, width, unit, decimals: null, min: kind === 'lines' ? 0 : null, max: null, calc: 'lastNotNull', steps: [{ value: null, color: 'green' }], step: 108, series, rows: [], more: 0, error: null, ...more };
}

const line = (minutes: number, level: string, message: string, detail = '') => ({ time: Date.now() - minutes * 60_000, level, service: 'shop', message, detail });
const rows = [
  line(2, 'WARN', 'Invalid data format: [W]'),
  line(9, 'ERROR', 'Reading the queue failed', 'java.net.SocketTimeoutException: Read timed out\n\tat com.example.shop.Queue.read(Queue.java:87)\n\tat com.example.shop.Worker.run(Worker.java:31)'),
  line(31, 'WARN', 'A consumer is slow, and this message is so long that it does not fit into a single line of the table on the screen of an iPad of the sixth generation'),
];

const names = ['orders', 'billing', 'telemetry-ingest', 'notifications', 'audit', 'search-index', 'reports', 'a-consumer-with-a-really-long-name-that-does-not-fit'];

export const charts: Charts = {
  title: 'Nachrichten', from: Math.floor(Date.now() / 1000) - 21_600, to: Math.floor(Date.now() / 1000), refresh: 30, skipped: ['Ohne Abholer'],
  panels: [
    chart('Speicher belegt', 'stat', 4, 'percentunit', [wave('', 0.7, 0)], { steps: [{ value: null, color: 'green' }, { value: 0.5, color: 'orange' }, { value: 0.95, color: 'red' }] }),
    chart('Streams', 'stat', 4, 'short', [{ name: '', points: [[0, 14]] }]),
    chart('Verbindungen', 'stat', 4, 'short', [{ name: '', points: [[0, 12_345]] }]),
    chart('Fehler', 'stat', 4, 'short', [{ name: '', points: [[0, 3]] }], { steps: [{ value: null, color: 'green' }, { value: 1, color: 'red' }] }),
    chart('Größe je Knoten', 'stat', 8, 'bytes', [wave('knoten-1', 3e9, 0), wave('knoten-2', 2e9, 1)]),
    chart('Rückstand je Abholer', 'lines', 12, 'short', names.map((name, index) => wave(name, 900 / (index + 1), index, index === 1)), { more: 2 }),
    chart('Nachrichten je Stream', 'lines', 12, 'cps', names.slice(0, 3).map((name, index) => wave(name, 4 / (index + 1), index * 2))),
    chart('Arbeitsspeicher', 'lines', 8, 'bytes', [wave('knoten-1', 9e7, 1)]),
    chart('Prozessor', 'lines', 8, 'percent', [wave('knoten-1', 12, 2)], { error: 'Grafana: HTTP 400 parse error', series: [] }),
    chart('Schnittstellenfehler', 'lines', 8, 'cps', [{ name: 'knoten-1', points: Array.from({ length: 200 }, (_, index) => [Math.floor(Date.now() / 1000) - (199 - index) * 108, 0] as const) }]),
    chart('Logging', 'log', 24, '', [], { rows, more: 1 }),
  ],
};

/** The last `span` seconds, but not more than there is. */
export function chartsOf(span: number, all: Charts = charts): Charts {
  const cut = all.panels.map((it) => ({ ...it, series: it.kind === 'stat' ? it.series : it.series.map((line) => ({ ...line, points: line.points.filter(([time]) => time >= all.to - span) })) }));
  return { ...all, from: all.to - span, panels: cut };
}
