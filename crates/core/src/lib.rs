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
