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

/** The checks of one system, or a single one without a system. */
export interface System {
  /** Stays the same while the entries change. */
  readonly key: string;
  readonly name: string;
  readonly group: string;
  readonly state: State;
  /** Whether it is a system and not just a check. */
  readonly several: boolean;
  /** In the order of the settings. */
  readonly entries: readonly EntryStatus[];
}

export interface Group {
  readonly name: string;
  readonly state: State;
  readonly systems: readonly System[];
}

/** Like `Map.groupBy`, which older systems do not have. */
function by(entries: readonly EntryStatus[], key: (entry: EntryStatus) => string): Map<string, EntryStatus[]> {
  const found = new Map<string, EntryStatus[]>();
  for (const entry of entries) found.set(key(entry), [...(found.get(key(entry)) ?? []), entry]);
  return found;
}

/** Problems come first, both the groups and their systems. Otherwise the order of the settings stays. */
export function grouped(entries: readonly EntryStatus[]): Group[] {
  const rank = ({ state }: { state: State }) => (isProblem(state) ? ORDER.indexOf(state) : ORDER.length);
  const byRank = (a: { state: State }, b: { state: State }) => rank(a) - rank(b);
  return [...by(entries, (entry) => entry.group)]
    .map(([name, members]) => {
      const systems = [...by(members, (entry) => (entry.system ? `system:${name}/${entry.system}` : entry.id))].map(([key, checks]): System => {
        const several = Boolean(checks[0]!.system);
        return { key, name: several ? checks[0]!.system : checks[0]!.name, group: name, state: worst(checks.map((it) => it.state)), several, entries: checks };
      });
      return { name, state: worst(members.map((entry) => entry.state)), systems: systems.sort(byRank) };
    })
    .sort(byRank);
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

/** With the day, where the time alone could be that of another one. */
export function dayAndTime(time: number): string {
  return `${new Date(time).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' })} ${timeOfDay(time)}`;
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
