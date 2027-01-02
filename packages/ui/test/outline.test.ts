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
import type { Entry } from '../src/platform/backend';
import { changeSystem, flat, merged, moved, outline, shifted } from '../src/settings/outline';

const entry = (id: string, group: string, system = '', symbol = ''): Entry => ({
  id, name: id, group, paused: false, link: '', check: { type: 'ping', host: id }, ...(system ? { system } : {}), ...(symbol ? { symbol } : {}),
});
const ids = (entries: readonly Entry[]) => entries.map((it) => it.id).join('');
const entries = [entry('a', 'Prod', 'TPM'), entry('b', 'Test'), entry('c', 'Prod'), entry('d', 'Prod', 'TPM', 'key'), entry('e', 'Test', 'TPM')];

test('what belongs together stands together', () => {
  const sections = outline(entries);
  expect(sections.map(({ group, blocks }) => [group, blocks.map((it) => [it.system, ids(it.entries)])])).toEqual([
    ['Prod', [['TPM', 'ad'], ['', 'c']]], ['Test', [['', 'b'], ['TPM', 'e']]],
  ]);
  expect(ids(flat(sections))).toBe('adcbe');
  expect(ids(flat(moved(sections, 1, 0)))).toBe('beadc');
});

test('a system changes as a whole, and its first check has the symbol', () => {
  const [tpm] = outline(entries)[0]!.blocks;
  const changed = changeSystem(entries, tpm!, { group: 'Test', system: 'TPM', symbol: 'car', dashboard: 'https://g.example.com/d/tpm' });
  expect(ids(outline(changed)[0]!.blocks[0]!.entries)).toBe('ade');
  expect(changed.map((it) => it.symbol)).toEqual(['car', undefined, undefined, undefined, undefined]);
  expect(changed.filter((it) => it.dashboard)).toHaveLength(1);
  expect(changed[1]).toBe(entries[1]);
});

test('a system that was loaded again is found by its ids, with what has joined it', () => {
  const [tpm] = outline(entries)[0]!.blocks;
  const again = [...structuredClone(entries), entry('f', 'Prod', 'TPM')];
  const change = { group: 'Prod', system: 'MES', symbol: '', dashboard: '' };
  expect(ids(changeSystem(again, tpm!, change).filter((it) => it.system === 'MES'))).toBe('adf');
  expect(() => changeSystem([], tpm!, change)).toThrow('TPM');
});

test('what cannot be moved stays', () => {
  const is = (id: string) => (it: string) => it === id;
  expect(shifted(['a', 'b'], is('b'), -1)).toEqual(['b', 'a']);
  expect(shifted(['a', 'b'], is('b'), 1)).toEqual(['a', 'b']);
  expect(shifted(['a', 'b'], is('c'), -1)).toEqual(['a', 'b']);
});

test('an edited entry takes over other changes, also a field that was removed', () => {
  const before = entry('a', 'Prod', 'TPM');
  const { system: _, ...now } = { ...before, paused: true };
  expect(merged(before, { ...before, name: 'A' }, now)).toEqual({ ...now, name: 'A' });
  const { system: __, ...without } = before;
  expect(merged(before, without, before)).toEqual(without);
});
