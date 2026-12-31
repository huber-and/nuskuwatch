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

//! The language of everything the backend writes: messages, notifications and the menu.

use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(false);

/// Both texts side by side, so that none can be forgotten.
pub fn t<T>(de: T, en: T) -> T {
    if GERMAN.load(Ordering::Relaxed) {
        de
    } else {
        en
    }
}

/// `setting` is `de`, `en`, or anything else for the language of the page's system.
pub fn choose(setting: &str, system: &str) {
    let language = match setting {
        "de" | "en" => setting,
        _ => system,
    };
    let german = language.to_lowercase().starts_with("de");
    GERMAN.store(german, Ordering::Relaxed);
}

pub fn code() -> &'static str {
    t("de", "en")
}
