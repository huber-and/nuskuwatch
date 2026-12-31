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

import { locale } from '@nuskuwatch/ui/core/i18n';

/** Values as Grafana's units want them. A unit that is not known here stays away: a bare number is better than a wrong one. */

const BINARY = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB'];
const DECIMAL = ['B', 'kB', 'MB', 'GB', 'TB', 'PB'];
const SHORT = ['', 'K', 'M', 'G', 'T'];
const PER_SECOND = new Set(['cps', 'ops', 'reqps', 'rps', 'wps', 'iops', 'eps', 'mps', 'recps', 'pps']);

/** The step between two names of a size: a scale should be even in what it shows. */
export function base(unit: string): number {
  return unit === 'bytes' || unit === 'binBps' ? 1024 : 1000;
}

function plain(value: number, decimals?: number | null): string {
  const size = Math.abs(value);
  const digits = decimals ?? (size === 0 || size >= 100 ? 0 : size >= 10 ? 1 : size >= 0.1 ? 2 : 4);
  return value.toLocaleString(locale(), { maximumFractionDigits: digits, minimumFractionDigits: decimals ?? 0 });
}

function scaled(value: number, names: readonly string[], step: number, decimals?: number | null): string {
  let left = value;
  let index = 0;
  while (Math.abs(left) >= step && index < names.length - 1) {
    left /= step;
    index++;
  }
  return `${plain(left, decimals)} ${names[index]}`.trim();
}

function time(seconds: number, decimals?: number | null): string {
  const size = Math.abs(seconds);
  if (size === 0) return '0 s';
  if (size < 0.001) return `${plain(seconds * 1e6, decimals)} µs`;
  if (size < 1) return `${plain(seconds * 1000, decimals)} ms`;
  if (size < 120) return `${plain(seconds, decimals)} s`;
  if (size < 7200) return `${plain(seconds / 60, decimals)} min`;
  if (size < 172_800) return `${plain(seconds / 3600, decimals)} h`;
  return `${plain(seconds / 86_400, decimals)} d`;
}

export function format(value: number, unit: string, decimals?: number | null): string {
  switch (unit) {
    case 'percent': return `${plain(value, decimals)} %`;
    case 'percentunit': return `${plain(value * 100, decimals)} %`;
    case 'bytes': return scaled(value, BINARY, 1024, decimals);
    case 'decbytes': return scaled(value, DECIMAL, 1000, decimals);
    case 'binBps': return `${scaled(value, BINARY, 1024, decimals)}/s`;
    case 'Bps': return `${scaled(value, DECIMAL, 1000, decimals)}/s`;
    case 's': return time(value, decimals);
    case 'ms': return time(value / 1000, decimals);
    case 'none': return plain(value, decimals);
  }
  const short = Math.abs(value) < 10_000 ? plain(value, decimals) : scaled(value, SHORT, 1000, decimals);
  return PER_SECOND.has(unit) ? `${short}/s` : short;
}

/** Clean numbers that cover the values, about four of them. */
export function ticks(min: number, max: number, unit: string): number[] {
  const step = base(unit);
  // For shares and sizes it is the shown number that should be clean.
  let factor = 1;
  while (Math.max(Math.abs(min), Math.abs(max)) / factor >= step && ['bytes', 'binBps'].includes(unit)) factor *= step;
  const rough = (max - min) / factor / 3;
  const power = 10 ** Math.floor(Math.log10(rough));
  const width = [1, 2, 2.5, 5, 10].find((it) => it * power >= rough * 0.999)! * power * factor;
  const first = Math.floor(min / width + 1e-9);
  const last = Math.ceil(max / width - 1e-9);
  return Array.from({ length: last - first + 1 }, (_, index) => (first + index) * width);
}
