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

/** Without a click after the finger is lifted, it was none. */
const CLICK = 400;
/** In case nobody says that the finger is gone. */
const LONGEST = 5000;

const waiting = new Set<() => void>();
let down = false;
let end: ReturnType<typeof setTimeout> | undefined;

function release(after: number): void {
  if (!down) return;
  clearTimeout(end);
  end = setTimeout(() => {
    down = false;
    const draws = [...waiting];
    waiting.clear();
    for (const draw of draws) draw();
  }, after);
}

document.addEventListener('pointerdown', () => {
  down = true;
  release(LONGEST);
}, true);
document.addEventListener('pointerup', () => release(CLICK), true);
// The handlers of the button come first.
for (const sign of ['click', 'pointercancel']) document.addEventListener(sign, () => release(0), true);
window.addEventListener('blur', () => release(0));

/** Draws at once, or as soon as no button is being pressed: one that is replaced meanwhile would lose its click. */
export function settled(draw: () => void): () => void {
  return () => {
    if (down) waiting.add(draw);
    else draw();
  };
}
