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
import { symbol, symbolChoice, SYMBOLS } from '../src/ui/symbol';

const drawn = (node: Element) => node.querySelector('svg')!.classList.value;

test('an entry shows its symbol, or that of its kind', () => {
  expect(drawn(symbol({ symbol: 'key', kind: 'http' }, 'ok'))).toContain('icon-tabler-key');
  expect(drawn(symbol({ symbol: '', kind: 'http' }, 'ok'))).toContain('icon-tabler-world');
  expect(drawn(symbol({ symbol: 'from-a-newer-version', kind: 'loki' }, 'ok'))).toContain('icon-tabler-file-text');
  expect(drawn(symbol({ symbol: 'constructor', kind: 'tls' }, 'ok'))).toContain('icon-tabler-certificate');
});

test('every state can be told without colours and has one name', () => {
  for (const state of ['ok', 'warning', 'down', 'unknown', 'paused'] as const) {
    const node = symbol({ symbol: 'key', kind: 'http' }, state);
    expect(node.querySelectorAll('.lamp')).toHaveLength(state === 'ok' ? 0 : 1);
    expect([node, ...node.querySelectorAll('*')].filter((it) => it.getAttribute('aria-label'))).toHaveLength(1);
  }
});

test('what is off on purpose does not look as if it runs', () => {
  const off = symbol({ symbol: '', kind: 'http', off: true }, 'ok');
  expect(off.classList.contains('off')).toBe(true);
  expect(off.getAttribute('aria-label')).toBe('Abgeschaltet');
  expect(symbol({ symbol: '', kind: 'http', off: true }, 'down').classList.contains('off')).toBe(false);
});

test('the choice starts with what is there', () => {
  expect(symbolChoice('key', 'http').value()).toBe('key');
  expect(symbolChoice(undefined, 'http').value()).toBe('');
  const { node, value } = symbolChoice('gone', 'http');
  expect(value()).toBe('');
  expect(node.querySelectorAll('input')).toHaveLength(Object.keys(SYMBOLS).length + 1);
  node.querySelector<HTMLInputElement>('input[value="car"]')!.checked = true;
  expect(value()).toBe('car');
});
