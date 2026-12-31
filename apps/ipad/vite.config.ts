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

import { defineConfig } from 'vitest/config';

export default defineConfig({
  clearScreen: false,
  // NuskuWatch uses 1421.
  server: { port: 1422, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } },
  build: {
    // WKWebView on iPadOS 17, the last version for the iPad of the sixth generation.
    target: 'safari17',
    rollupOptions: { input: ['index.html', 'settings.html'] },
  },
  test: { environment: 'jsdom' },
});
