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

//! Tokens and passwords in the keychain of the system. They never travel back to the page.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use keyring::{Entry, Error};

const SERVICE: &str = "io.github.huber-and.nuskuwatch";

type Lookup = Result<Option<String>, String>;

#[derive(Default)]
pub struct Secrets {
    /// Also remembers refusals: otherwise the system would ask the user again before every check.
    known: Mutex<HashMap<String, Lookup>>,
    /// For trying things out without the keychain.
    in_memory: bool,
}

impl Secrets {
    pub fn new(in_memory: bool) -> Self {
        Self {
            in_memory,
            ..Self::default()
        }
    }

    /// May block while the system asks the user.
    pub fn get(&self, holder: &str) -> Lookup {
        let mut known = self.known.lock().unwrap();
        if let Some(lookup) = known.get(holder) {
            return lookup.clone();
        }
        let lookup = if self.in_memory {
            Ok(None)
        } else {
            match Entry::new(SERVICE, holder).and_then(|entry| entry.get_password()) {
                Ok(secret) => Ok(Some(secret)),
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        };
        known.insert(holder.into(), lookup.clone());
        lookup
    }

    /// `None` removes the secret.
    pub fn set(&self, holder: &str, secret: Option<&str>) -> Result<(), String> {
        if !self.in_memory {
            let entry = Entry::new(SERVICE, holder).map_err(|error| error.to_string())?;
            let result = match secret {
                Some(secret) => entry.set_password(secret),
                None => entry.delete_credential(),
            };
            match result {
                Ok(()) | Err(Error::NoEntry) => (),
                Err(error) => return Err(error.to_string()),
            }
        }
        let mut known = self.known.lock().unwrap();
        known.insert(holder.into(), Ok(secret.map(Into::into)));
        Ok(())
    }

    /// Lets the system ask again after a refusal.
    pub fn forget_refusals(&self) {
        self.known.lock().unwrap().retain(|_, it| it.is_ok());
    }
}

/// What to store when the configuration changes. `old` and `new` name the holders with the server each secret is for.
/// A secret does not follow its holder to another server: it has to be entered again.
pub fn changes(
    old: &BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
    given: &HashMap<String, String>,
) -> Vec<(String, Option<String>)> {
    let stored = new
        .keys()
        .filter_map(|holder| Some((holder.clone(), Some(given.get(holder)?.clone()))));
    let removed = old
        .iter()
        .filter(|(holder, server)| {
            !given.contains_key(*holder) && new.get(*holder) != Some(*server)
                || !new.contains_key(*holder)
        })
        .map(|(holder, _)| (holder.clone(), None));
    stored.chain(removed).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_stays_with_its_server() {
        let holders = |list: &[(&str, &str)]| -> BTreeMap<String, String> {
            list.iter()
                .map(|(a, b)| ((*a).into(), (*b).into()))
                .collect()
        };
        let old = holders(&[
            ("same", "a"),
            ("moved", "a"),
            ("gone", "a"),
            ("renewed", "a"),
        ]);
        let new = holders(&[
            ("same", "a"),
            ("moved", "b"),
            ("renewed", "b"),
            ("new", "c"),
        ]);
        let given = [("renewed", "1"), ("new", "2"), ("stranger", "3")]
            .map(|(a, b)| (a.to_string(), b.to_string()));
        let mut changes = changes(&old, &new, &given.into());
        changes.sort();
        let some = |text: &str| Some(text.to_string());
        assert_eq!(
            changes,
            [
                ("gone".into(), None),
                ("moved".into(), None),
                ("new".into(), some("2")),
                ("renewed".into(), some("1")),
            ]
        );
    }

    #[test]
    fn remembers_in_memory() {
        let secrets = Secrets::new(true);
        assert_eq!(secrets.get("a"), Ok(None));
        secrets.set("a", Some("x")).unwrap();
        assert_eq!(secrets.get("a"), Ok(Some("x".into())));
        secrets.set("a", None).unwrap();
        assert_eq!(secrets.get("a"), Ok(None));
    }
}
