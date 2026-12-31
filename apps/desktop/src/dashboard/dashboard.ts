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
import { grouped } from '@nuskuwatch/ui/core/states';
import { closer, type Closer } from '@nuskuwatch/ui/dashboard/closer';
import { element } from '@nuskuwatch/ui/ui/dom';
import { call, on } from '../platform/backend';

const content = document.getElementById('content')!;
let shown: string | null = null;
let look: Closer | undefined;

/** The backend knows which system was chosen last. The window stays the same. */
async function show(): Promise<void> {
  const id = await call('shown_dashboard');
  if (look && id === shown) {
    look.reload();
    return;
  }
  const { entries } = await call('status');
  const systems = grouped(entries).flatMap((group) => group.systems);
  const system = systems.find((it) => it.entries.some((entry) => entry.id === id));
  look?.close();
  shown = id;
  look = system && id !== null ? closer(system, id) : undefined;
  content.replaceChildren(look?.node ?? element('p', 'empty', t('Diesen Eintrag gibt es nicht mehr.', 'This entry is gone.')));
  scrollTo(0, 0);
}

await on('dashboard', () => void show());
await show();
