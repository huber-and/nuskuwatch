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

import type { EntryStatus, State } from '../platform/backend';
import { locale, t } from './i18n';

/** The worst first. */
const ORDER: readonly State[] = ['down', 'warning', 'unknown', 'ok', 'paused'];

export const STATE_LABELS: Readonly<Record<State, string>> = {
  ok: t('In Ordnung', 'OK'),
  warning: t('Warnung', 'Warning'),
  down: t('Gestört', 'Down'),
  unknown: t('Unbekannt', 'Unknown'),
  paused: t('Pausiert', 'Paused'),
};

export function worst(states: readonly State[]): State {
  return ORDER.find((state) => states.includes(state)) ?? 'paused';
}

export function isProblem(state: State): boolean {
  return state === 'down' || state === 'warning' || state === 'unknown';
}

export interface Group {
  readonly name: string;
  readonly state: State;
  readonly entries: readonly EntryStatus[];
}

/** Problems come first, both the groups and their entries. Otherwise the order of the settings stays. */
export function grouped(entries: readonly EntryStatus[]): Group[] {
  const names = [...new Set(entries.map((entry) => entry.group))];
  const rank = (state: State) => (isProblem(state) ? ORDER.indexOf(state) : ORDER.length);
  return names
    .map((name) => {
      const members = entries.filter((entry) => entry.group === name).sort((a, b) => rank(a.state) - rank(b.state));
      return { name, state: worst(members.map((entry) => entry.state)), entries: members };
    })
    .sort((a, b) => rank(a.state) - rank(b.state));
}

/** Such as "5 min", rounded down. */
export function duration(milliseconds: number): string {
  const seconds = Math.max(0, Math.floor(milliseconds / 1000));
  if (seconds < 60) return `${seconds} s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min`;
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} h`;
  const days = Math.floor(seconds / 86400);
  return t(days === 1 ? '1 Tag' : `${days} Tagen`, days === 1 ? '1 day' : `${days} days`);
}

export function timeOfDay(time: number): string {
  return new Date(time).toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' });
}

/** How many entries need attention. */
export function title(entries: readonly EntryStatus[]): string {
  const problems = entries.filter((entry) => isProblem(entry.state)).length;
  if (problems) return t(`${problems} von ${entries.length} auffällig`, `${problems} of ${entries.length} need attention`);
  return entries.length ? t('Alles in Ordnung', 'All is well') : 'NuskuWatch';
}

/** What an entry says, and for how long. */
export function describe(entry: EntryStatus): string {
  if (entry.state === 'paused') return STATE_LABELS.paused;
  if (!entry.outcome) return entry.checking ? t('Wird geprüft …', 'Checking …') : t('Noch nicht geprüft', 'Not checked yet');
  const { message, at } = entry.outcome;
  const parts = [at === null ? message : t(`${message} um ${timeOfDay(at)}`, `${message} at ${timeOfDay(at)}`)];
  if (entry.unconfirmed) parts.push(t('wird noch einmal geprüft', 'will be checked again'));
  else parts.push(t(`seit ${duration(Date.now() - entry.since)}`, `for ${duration(Date.now() - entry.since)}`));
  return parts.join(' · ');
}
