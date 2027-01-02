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

//! Carries out a check: finds its secret, asks the source and judges the answer.

use super::{blocking, now, Monitor};
use crate::checks::{grafana, http, loki, ping, tcp, tls, workloads};
use crate::config::{origin, Auth, Check, Config, Entry, Grafana};
use crate::kubectl::{Kubectl, Problem};
use crate::lang::t;
use crate::state::{Outcome, State};

/// What a check found out about its source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Access {
    Open,
    /// To be left alone until the user has signed in.
    Blocked,
    /// To be left alone until its server answers. kubectl could open a login window every time.
    Unreachable,
}

/// What a check needs beside the entry itself.
#[derive(Clone)]
pub(super) struct Context {
    pub(super) config: Config,
    kubectl: Kubectl,
}

impl Context {
    pub(super) fn new(config: Config) -> Self {
        let kubectl = Kubectl {
            program: config.settings.kubectl.clone(),
            kubeconfig: config.settings.kubeconfig.clone(),
        };
        Self { config, kubectl }
    }
}

impl Monitor {
    /// One outcome per entry.
    pub(super) async fn ask(
        &self,
        entries: &[Entry],
        context: &Context,
        unreachable: bool,
    ) -> (Vec<Outcome>, Access) {
        let Some(first) = entries.first() else {
            return (Vec::new(), Access::Open);
        };
        let failed = |error: String| vec![Outcome::new(State::Unknown, error); entries.len()];
        if !self.programs && first.check.needs_program() {
            let text = t(
                "Auf diesem Gerät nicht möglich",
                "Not possible on this device",
            );
            return (failed(text.into()), Access::Open);
        }
        match &first.check {
            Check::Workloads {
                context: cluster,
                namespace,
                ..
            } => {
                let (kubectl, cluster, namespace) =
                    (context.kubectl.clone(), cluster.clone(), namespace.clone());
                let no_answer = || {
                    let text = t(
                        "Der Cluster ist nicht erreichbar",
                        "The cluster cannot be reached",
                    );
                    (failed(text.into()), Access::Unreachable)
                };
                if unreachable && !workloads::answers(&kubectl, &cluster).await {
                    return no_answer();
                }
                let found = {
                    let (kubectl, cluster) = (kubectl.clone(), cluster.clone());
                    blocking(move || workloads::fetch(&kubectl, &cluster, &namespace)).await
                };
                match found {
                    Ok(found) => {
                        let judge = |entry: &Entry| match &entry.check {
                            Check::Workloads { names, .. } => workloads::judge(&found, names),
                            _ => unreachable!("grouped by source"),
                        };
                        (entries.iter().map(judge).collect(), Access::Open)
                    }
                    // Such as without the VPN. That passes without the user.
                    Err(Problem::SignIn(_)) if !workloads::answers(&kubectl, &cluster).await => {
                        no_answer()
                    }
                    Err(Problem::SignIn(text)) => {
                        let hint = t(
                            "Nach der Anmeldung „Jetzt prüfen“ wählen.",
                            "Choose \"Check now\" after signing in.",
                        );
                        (failed(format!("{text} – {hint}")), Access::Blocked)
                    }
                    Err(Problem::Other(text)) => (failed(text), Access::Open),
                }
            }
            Check::Grafana { instance, .. } => {
                let (instance, token) = match self.grafana(instance, context).await {
                    Ok(found) => found,
                    Err(error) => return (failed(error), Access::Open),
                };
                let rules = match grafana::fetch(instance, token.as_deref()).await {
                    Ok(rules) => rules,
                    Err(error) => return (failed(error), Access::Open),
                };
                let judge = |entry: &Entry| match &entry.check {
                    Check::Grafana {
                        folders,
                        groups,
                        without,
                        labels,
                        firing,
                        ..
                    } => {
                        let filter = grafana::Filter {
                            folders,
                            groups,
                            without,
                            labels,
                        };
                        grafana::judge(&rules, instance, filter, *firing)
                    }
                    _ => unreachable!("grouped by source"),
                };
                (entries.iter().map(judge).collect(), Access::Open)
            }
            Check::Loki(loki) => match self.grafana(&loki.instance, context).await {
                Ok((instance, token)) => {
                    let (since, confirmed) = self.read_to(&first.id);
                    let token = token.as_deref();
                    let outcome = loki::check(loki, instance, token, since, confirmed, now()).await;
                    (vec![outcome], Access::Open)
                }
                Err(error) => (failed(error), Access::Open),
            },
            Check::Http(http) => {
                let secret = if http.auth == Auth::None {
                    Ok(None)
                } else {
                    self.secret(format!("check:{}", first.id), origin(&http.url))
                        .await
                };
                match secret {
                    Ok(secret) => (
                        vec![http::check(http, secret.as_deref()).await],
                        Access::Open,
                    ),
                    Err(error) => (failed(error), Access::Open),
                }
            }
            Check::Tcp { host, port } => (vec![tcp::check(host, *port).await], Access::Open),
            Check::Tls {
                host,
                port,
                warn_days,
            } => (
                vec![tls::check(host, *port, *warn_days).await],
                Access::Open,
            ),
            Check::Ping { host } => {
                let host = host.clone();
                (
                    vec![blocking(move || ping::check(&host)).await],
                    Access::Open,
                )
            }
        }
    }

    /// An instance with its token.
    pub(super) async fn grafana<'a>(
        &self,
        id: &str,
        context: &'a Context,
    ) -> Result<(&'a Grafana, Option<String>), String> {
        let instance = context.config.instance(id).ok_or("Grafana?")?;
        let token = self
            .secret(format!("grafana:{id}"), origin(&instance.url))
            .await?;
        Ok((instance, token))
    }

    /// The system may ask the user first. The other checks must not wait for that.
    pub async fn secret(&self, holder: String, server: String) -> Result<Option<String>, String> {
        let secrets = self.secrets.clone();
        let found = blocking(move || secrets.get(&holder, &server)).await;
        found.map_err(|error| {
            t(
                format!("Kein Zugriff auf den Schlüsselbund: {error}"),
                format!("No access to the keychain: {error}"),
            )
        })
    }

    /// Tries an entry that is not stored yet.
    pub async fn try_out(&self, entry: Entry, config: Config) -> Outcome {
        let context = Context::new(config);
        let (mut outcomes, _) = self
            .ask(std::slice::from_ref(&entry), &context, false)
            .await;
        outcomes.remove(0).limited()
    }
}
