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

#[cfg(not(target_os = "ios"))]
use keyring::{Entry, Error};
#[cfg(target_os = "ios")]
use keyring_core::{Entry, Error};

const SERVICE: &str = "io.github.huber-and.nuskuwatch";

type Lookup = Result<Option<String>, String>;

#[derive(Default)]
pub struct Secrets {
    /// Also remembers refusals: otherwise the system would ask the user again before every check.
    known: Mutex<HashMap<String, Lookup>>,
    /// Held while the system asks the user, so that it asks one question at a time. What is known can still be read.
    asking: Mutex<()>,
    /// Holders whose secret may still be stored without its server, as before 0.1.0, with the server it was meant for.
    unbound: BTreeMap<String, String>,
    /// For trying things out without the keychain.
    in_memory: bool,
}

/// The server is part of the name. So a secret never reaches another one, however the configuration changed.
fn account(holder: &str, server: &str) -> String {
    format!("{holder} {server}")
}

#[cfg(not(target_os = "ios"))]
fn entry(account: &str) -> Result<Entry, Error> {
    Entry::new(SERVICE, account)
}

/// Readable while the device is unlocked, and never part of what moves to another device.
#[cfg(target_os = "ios")]
fn entry(account: &str) -> Result<Entry, Error> {
    use apple_native_keyring_store::protected::{AccessPolicy, Cred};
    let policy = AccessPolicy::WhenUnlockedThisDeviceOnly;
    Cred::build(SERVICE, account, policy, None, false)
}

/// Moves a secret to the name that holds its server.
fn bind(holder: &str, account: &str) -> Result<Option<String>, Error> {
    let old = entry(holder)?;
    let secret = match old.get_password() {
        Ok(secret) => secret,
        Err(Error::NoEntry) => return Ok(None),
        Err(error) => return Err(error),
    };
    entry(account)?.set_password(&secret)?;
    if let Err(error) = old.delete_credential() {
        crate::log::note(&error.to_string());
    }
    Ok(Some(secret))
}

impl Secrets {
    pub fn new(in_memory: bool) -> Self {
        Self {
            in_memory,
            ..Self::default()
        }
    }

    pub fn expect_unbound(&mut self, holders: BTreeMap<String, String>) {
        self.unbound = holders;
    }

    fn known(&self, account: &str) -> Option<Lookup> {
        self.known.lock().unwrap().get(account).cloned()
    }

    /// May block while the system asks the user.
    pub fn get(&self, holder: &str, server: &str) -> Lookup {
        let account = account(holder, server);
        if let Some(lookup) = self.known(&account) {
            return lookup;
        }
        let _asking = self.asking.lock().unwrap();
        // Somebody else may have asked meanwhile.
        if let Some(lookup) = self.known(&account) {
            return lookup;
        }
        let lookup = if self.in_memory {
            Ok(None)
        } else {
            match entry(&account).and_then(|entry| entry.get_password()) {
                Ok(secret) => Ok(Some(secret)),
                Err(Error::NoEntry) if self.unbound.get(holder).is_some_and(|it| it == server) => {
                    bind(holder, &account).map_err(|error| error.to_string())
                }
                Err(Error::NoEntry) => Ok(None),
                Err(error) => Err(error.to_string()),
            }
        };
        self.known.lock().unwrap().insert(account, lookup.clone());
        lookup
    }

    /// `None` removes the secret.
    pub fn set(&self, holder: &str, server: &str, secret: Option<&str>) -> Result<(), String> {
        let account = account(holder, server);
        let _asking = self.asking.lock().unwrap();
        if !self.in_memory {
            let entry = entry(&account).map_err(|error| error.to_string())?;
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
        known.insert(account, Ok(secret.map(Into::into)));
        Ok(())
    }

    /// Lets the system ask again after a refusal.
    pub fn forget_refusals(&self) {
        self.known.lock().unwrap().retain(|_, it| it.is_ok());
    }
}

/// The holders of secrets that are gone or have moved to another server, with the server they had.
pub fn unused(
    old: BTreeMap<String, String>,
    new: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    old.into_iter()
        .filter(|(holder, server)| new.get(holder) != Some(server))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_stays_with_its_server() {
        let secrets = Secrets::new(true);
        secrets.set("a", "https://one", Some("x")).unwrap();
        assert_eq!(secrets.get("a", "https://one"), Ok(Some("x".into())));
        assert_eq!(secrets.get("a", "https://two"), Ok(None));

        let holders = |list: &[(&str, &str)]| -> BTreeMap<String, String> {
            let owned = list.iter().map(|(a, b)| ((*a).into(), (*b).into()));
            owned.collect()
        };
        let old = holders(&[("same", "a"), ("moved", "a"), ("gone", "a")]);
        let new = holders(&[("same", "a"), ("moved", "b"), ("new", "c")]);
        let expected = [("gone", "a"), ("moved", "a")].map(|(a, b)| (a.into(), b.into()));
        assert_eq!(unused(old, &new), expected);
    }

    #[test]
    fn what_is_known_can_be_read_while_the_system_asks() {
        let secrets = Secrets::new(true);
        secrets.set("a", "s", Some("x")).unwrap();
        let _asking = secrets.asking.lock().unwrap();
        assert_eq!(secrets.get("a", "s"), Ok(Some("x".into())));
        secrets.forget_refusals();
    }

    #[test]
    fn remembers_in_memory() {
        let secrets = Secrets::new(true);
        assert_eq!(secrets.get("a", "s"), Ok(None));
        secrets.set("a", "s", Some("x")).unwrap();
        assert_eq!(secrets.get("a", "s"), Ok(Some("x".into())));
        secrets.set("a", "s", None).unwrap();
        assert_eq!(secrets.get("a", "s"), Ok(None));
    }
}
