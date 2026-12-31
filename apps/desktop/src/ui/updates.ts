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
import type { Updates } from '../platform/backend';

/** What there is to say about a new version, if anything. */
export function updateText({ version, step, percent }: Updates): string | undefined {
  if (step === 'downloading') return t('Lade Update …', 'Downloading update …') + (percent === null ? '' : ` ${percent} %`);
  if (step === 'installing') return t('Installiere …', 'Installing …');
  if (version === null) return undefined;
  return t(`NuskuWatch ${version} ist verfügbar.`, `NuskuWatch ${version} is available.`);
}

export const installLabel = () => t('Installieren', 'Install');
export const installHint = () => t('Lädt die neue Version und startet NuskuWatch neu', 'Downloads the new version and restarts NuskuWatch');
