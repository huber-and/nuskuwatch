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

import { isTauri } from '@tauri-apps/api/core';
import { call, on } from '@nuskuwatch/ui/platform/backend';
import { locale, setLocale } from '@nuskuwatch/ui/core/i18n';

/** Sets the language before any module with texts loads. */
export async function prepare(): Promise<void> {
  if (import.meta.env.DEV && !isTauri()) await import('../../dev/mock-tauri');
  setLocale(await call('language'));
  document.documentElement.lang = locale();
  await on('config', async () => {
    // The settings window has changed the language itself and may still have a dialog open.
    if (!document.body.classList.contains('settings') && (await call('language')) !== locale()) location.reload();
  });
}
