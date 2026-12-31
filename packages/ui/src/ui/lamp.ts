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

import { STATE_LABELS } from '../core/states';
import type { State } from '../platform/backend';

/** The same shapes as in `src-tauri/src/icons.rs`, so that a state can be read without seeing colours. */
const SHAPES: Readonly<Record<State, string>> = {
  ok: '<circle cx="8" cy="8" r="5.6"/>',
  warning: '<path fill-rule="evenodd" d="M8 1.6 14.2 13.8H1.8ZM7.3 5.8V10h1.4V5.8ZM7.3 11v1.4h1.4V11Z"/>',
  down: '<path fill-rule="evenodd" d="M2 2h12v12H2ZM5.4 4.3 4.3 5.4 6.9 8 4.3 10.6l1.1 1.1L8 9.1l2.6 2.6 1.1-1.1L9.1 8l2.6-2.6-1.1-1.1L8 6.9Z"/>',
  unknown: '<circle cx="8" cy="8" r="4.7" fill="none" stroke="currentColor" stroke-width="1.9"/>',
  paused: '<path d="M4 3h2.6v10H4ZM9.4 3H12v10H9.4Z"/>',
};

export function lamp(state: State): SVGSVGElement {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 16 16');
  svg.setAttribute('class', `lamp ${state}`);
  svg.setAttribute('fill', 'currentColor');
  svg.setAttribute('role', 'img');
  svg.setAttribute('aria-label', STATE_LABELS[state]);
  svg.innerHTML = SHAPES[state];
  return svg;
}
