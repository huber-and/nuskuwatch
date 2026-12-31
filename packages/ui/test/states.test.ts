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
import { duration, grouped, worst } from '../src/core/states';
import type { EntryStatus, State } from '../src/platform/backend';

const entry = (name: string, group: string, state: State) => ({ name, group, state }) as EntryStatus;

test('puts problems first and keeps the order of the rest', () => {
  const groups = grouped([
    entry('a', 'Test', 'ok'), entry('b', 'Test', 'warning'), entry('c', 'Prod', 'paused'),
    entry('d', 'Prod', 'ok'), entry('e', 'Prod', 'down'), entry('f', 'Dev', 'ok'),
  ]);
  expect(groups.map(({ name, state, entries }) => [name, state, entries.map((it) => it.name).join('')])).toEqual([
    ['Prod', 'down', 'ecd'], ['Test', 'warning', 'ba'], ['Dev', 'ok', 'f'],
  ]);
});

test('finds the worst state', () => {
  expect(worst(['ok', 'unknown', 'warning'])).toBe('warning');
  expect(worst([])).toBe('paused');
});

test('writes durations', () => {
  expect([5_000, 61_000, 7_300_000, 86_400_000, 200_000_000, -5].map(duration)).toEqual(['5 s', '1 min', '2 h', '1 Tag', '2 Tagen', '0 s']);
});
