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

// Stops a release before the builds if its tag does not match the version in every file that has one.
//
//   node scripts/check-version.mjs <tag>
import { readFileSync } from 'node:fs';

const [tag] = process.argv.slice(2);
const read = (path) => readFileSync(path, 'utf8');
// Both apps belong together, so they have the same.
const versions = [['apps/desktop', 'nuskuwatch'], ['apps/ipad', 'nuskuboard']].flatMap(([app, crate]) => [
  [`${app}/package.json`, JSON.parse(read(`${app}/package.json`)).version],
  [`package-lock.json: ${app}`, JSON.parse(read('package-lock.json')).packages[app].version],
  [`${app}/src-tauri/Cargo.toml`, /^version = "(.+)"$/m.exec(read(`${app}/src-tauri/Cargo.toml`))?.[1]],
  [`Cargo.lock: ${crate}`, new RegExp(`name = "${crate}"\\r?\\nversion = "(.+)"`).exec(read('Cargo.lock'))?.[1]],
]);
const wrong = versions.filter(([, version]) => tag !== `v${version}`);
if (wrong.length) throw new Error(`tag ${tag} does not match ${wrong.map(([file, version]) => `${file} (${version})`).join(', ')}`);
