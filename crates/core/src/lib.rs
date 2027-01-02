// Copyright 2026 Andreas Huber
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//      http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// Author: Andreas Huber

//! What the apps share: the checks, their schedule and the configuration. It knows no window and no app.

pub mod checks;
pub mod config;
pub mod dashboard;
pub mod kubectl;
pub mod lang;
pub mod live;
pub mod log;
pub mod monitor;
mod notify;
pub mod process;
pub mod remote;
pub mod secrets;
pub mod session;
pub mod state;
pub mod sync;

/// Has to run before the first connection.
pub fn prepare() {
    rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .expect("the first and only provider");
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// The pages describe in `backend.ts` what they get. This writes down what they really get, and `npm run build` compares
    /// the two. After a change: run the tests with `UPDATE=1`, then `npm run build`.
    pub fn sample(name: &str, values: &[impl serde::Serialize]) {
        let values = serde_json::to_string_pretty(values).unwrap();
        let text = format!(
            "// Written by the tests of crates/core, see `sample` in its lib.rs.\nimport type {{ {name} }} from '../../src/platform/backend';\n\nexport const samples = {values} satisfies {name}[];\n"
        );
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/ui/test/samples");
        let path = folder.join(format!("{name}.ts"));
        if std::env::var_os("UPDATE").is_some() {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, &text).unwrap();
        }
        let known = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            known.replace('\r', "") == text,
            "{name} has changed for the pages, see `sample`"
        );
    }
}
