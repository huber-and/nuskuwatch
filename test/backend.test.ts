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
import main from '../src-tauri/src/main.rs?raw';
import { BACKEND_COMMANDS } from '../src/platform/backend';

test('page and backend know the same commands', () => {
  const list = /generate_handler!\[([^\]]+)\]/.exec(main)![1]!;
  expect(list.split(',').map((name) => name.trim()).filter(Boolean).sort()).toEqual([...BACKEND_COMMANDS].sort());
});
