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

import type { Entry } from '../platform/backend';

/** A system with its checks, or a single check without one. */
export interface Block {
  readonly key: string;
  /** Empty for a single check. */
  readonly system: string;
  readonly entries: readonly Entry[];
}

export interface Section {
  readonly group: string;
  readonly blocks: readonly Block[];
}

/** The entries as they are shown: what belongs together stands together, in the order of its first entry. */
export function outline(entries: readonly Entry[]): Section[] {
  const sections = new Map<string, Map<string, Entry[]>>();
  for (const entry of entries) {
    const blocks = sections.get(entry.group) ?? new Map<string, Entry[]>();
    sections.set(entry.group, blocks);
    const key = entry.system ? systemKey(entry.group, entry.system) : entry.id;
    blocks.set(key, [...(blocks.get(key) ?? []), entry]);
  }
  return [...sections].map(([group, blocks]) => ({
    group, blocks: [...blocks].map(([key, members]) => ({ key, system: members[0]!.system ?? '', entries: members })),
  }));
}

export function systemKey(group: string, system: string): string {
  return `system:${group}/${system}`;
}

export function flat(sections: readonly Section[]): Entry[] {
  return sections.flatMap(({ blocks }) => blocks.flatMap((block) => block.entries));
}

export function moved<T>(items: readonly T[], from: number, to: number): T[] {
  const copy = [...items];
  copy.splice(to, 0, ...copy.splice(from, 1));
  return copy;
}

/** Gives a system another name, group, symbol or dashboard. With the name of another system of that group they become one. */
export function changeSystem(entries: readonly Entry[], block: Block, { group, system, symbol, dashboard }: { group: string; system: string; symbol: string; dashboard: string }): Entry[] {
  return entries.map((entry) => {
    if (!block.entries.includes(entry)) return entry;
    const { symbol: _, dashboard: __, ...rest } = entry;
    // The first one speaks for the system.
    if (entry !== block.entries[0]) return { ...rest, group, system };
    return { ...rest, group, system, ...(symbol ? { symbol } : {}), ...(dashboard ? { dashboard } : {}) };
  });
}
