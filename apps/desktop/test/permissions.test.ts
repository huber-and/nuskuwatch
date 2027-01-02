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

const rights = import.meta.glob<{ permissions: string[] }>('../src-tauri/capabilities/*.json', { eager: true, import: 'default' });
const everywhere = import.meta.glob<string>(['../src/core/*.ts', '../src/ui/*.ts'], { eager: true, query: '?raw', import: 'default' });
const pages = {
  popover: import.meta.glob<string>('../src/popover/*.ts', { eager: true, query: '?raw', import: 'default' }),
  settings: import.meta.glob<string>(['../src/settings/*.ts', '../../../packages/ui/src/settings/*.ts'], { eager: true, query: '?raw', import: 'default' }),
  dashboard: import.meta.glob<string>(['../src/dashboard/*.ts', '../../../packages/ui/src/dashboard/*.ts'], { eager: true, query: '?raw', import: 'default' }),
};
const allowed = (name: string) => rights[`../src-tauri/capabilities/${name}.json`]!.permissions.filter((it) => !it.startsWith('core:'));

/** The mock of the other tests answers everything. In the app, a command that is missing here is refused. */
test.each(Object.entries(pages))('the page %s may call what it calls, and no more', (page, files) => {
  const sources = Object.values({ ...files, ...everywhere });
  const called = sources.flatMap((source) => [...source.matchAll(/\bcall\('(\w+)'/g)].map((match) => `allow-${match[1]!.replaceAll('_', '-')}`));
  expect(called.length).toBeGreaterThan(1);
  expect(new Set([...called, ...allowed('default')])).toEqual(new Set([...allowed(page), ...allowed('default')]));
});
