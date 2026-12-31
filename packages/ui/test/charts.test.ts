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

import { expect, test } from 'vitest';
import { judged } from '../src/dashboard/charts';
import { weight } from '../src/dashboard/log';
import { format, ticks } from '../src/dashboard/format';

test('values look like their unit', () => {
  const shown = (value: number, unit: string, decimals?: number) => format(value, unit, decimals).replace(',', '.');
  expect(shown(0.332, 'percentunit')).toBe('33.2 %');
  expect(shown(1536, 'bytes')).toBe('1.5 KiB');
  expect(shown(1500, 'decbytes')).toBe('1.5 kB');
  expect(shown(0.25, 's')).toBe('250 ms');
  expect(shown(7200, 's')).toBe('2 h');
  expect(shown(2.5, 'cps')).toBe('2.5/s');
  expect(shown(12_345, 'short')).toBe('12.3 K');
  expect(shown(3, 'short', 0)).toBe('3');
  expect(shown(7, 'something')).toBe('7');
});

test('a scale has clean numbers and covers everything', () => {
  expect(ticks(0, 7.2, 'short')).toEqual([0, 2.5, 5, 7.5]);
  expect(ticks(0, 150 * 1024 ** 2, 'bytes').map((it) => it / 1024 ** 2)).toEqual([0, 50, 100, 150]);
  for (const [min, max] of [[0, 1], [-3, 4], [0.001, 0.0011], [99, 101], [0, 1e12]] as const) {
    const scale = ticks(min, max, 'short');
    expect(scale[0]).toBeLessThanOrEqual(min + 1e-9);
    expect(scale.at(-1)).toBeGreaterThanOrEqual(max - 1e-9);
    expect(scale.length).toBeGreaterThan(1);
    expect(scale.length).toBeLessThan(8);
  }
});

test('thresholds become states', () => {
  const steps = [{ value: null, color: 'green' }, { value: 0.7, color: 'orange' }, { value: 0.8, color: 'red' }];
  expect([0.1, 0.7, 0.9].map((value) => judged(value, steps))).toEqual([undefined, 'warning', 'down']);
  expect(judged(1, [])).toBeUndefined();
});

test('levels of a log', () => {
  expect(['ERROR', 'fatal', 'Warning', 'warn', 'INFO', ''].map(weight)).toEqual(['down', 'down', 'warning', 'warning', undefined, undefined]);
});
