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

//! Compares the ready replicas of Deployments, StatefulSets and DaemonSets with the wanted ones.

use serde_json::Value;

use super::{tcp, tls};
use crate::kubectl::{Kubectl, Problem};
use crate::lang::t;
use crate::state::{Detail, Outcome, State};

/// All workloads of a namespace, in one call.
pub fn fetch(kubectl: &Kubectl, context: &str, namespace: &str) -> Result<Vec<Detail>, Problem> {
    let what = "deployments.apps,statefulsets.apps,daemonsets.apps";
    let mut workloads: Vec<Detail> = kubectl
        .list(context, namespace, what)?
        .iter()
        .map(workload)
        .collect();
    workloads.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(workloads)
}

/// Whether the server of a context can be reached. If not, a missing sign-in is not what is wrong.
pub async fn answers(kubectl: &Kubectl, context: &str) -> bool {
    // kubectl takes these into account, a direct connection does not.
    if ["HTTPS_PROXY", "https_proxy"]
        .map(std::env::var_os)
        .iter()
        .any(Option::is_some)
    {
        return true;
    }
    let (kubectl, context) = (kubectl.clone(), context.to_string());
    let server = tauri::async_runtime::spawn_blocking(move || kubectl.server(&context)).await;
    let Ok(Some(server)) = server else {
        // Nothing is known about it. Better no login windows then.
        return true;
    };
    let host = server.host_str().unwrap_or_default();
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = server.port_or_known_default().unwrap_or(443);
    if server.scheme() == "https" {
        tls::answers(host, port).await
    } else {
        tcp::connect(host, port).await.is_ok()
    }
}

fn workload(item: &Value) -> Detail {
    let kind = item["kind"].as_str().unwrap_or_default().to_lowercase();
    let name = item["metadata"]["name"].as_str().unwrap_or_default();
    let status = &item["status"];
    let count = |value: &Value| value.as_u64().unwrap_or(0);
    let (ready, wanted) = if kind == "daemonset" {
        (
            count(&status["numberReady"]),
            count(&status["desiredNumberScheduled"]),
        )
    } else {
        let wanted = item["spec"]["replicas"].as_u64().unwrap_or(1);
        (count(&status["readyReplicas"]), wanted)
    };
    let state = if ready >= wanted {
        State::Ok
    } else if ready == 0 {
        State::Down
    } else {
        State::Warning
    };
    Detail {
        name: name.into(),
        state,
        message: t(
            format!("{ready} von {wanted} bereit"),
            format!("{ready} of {wanted} ready"),
        ),
        link: None,
        workload: Some(format!("{kind}/{name}")),
    }
}

/// The part of the namespace an entry asks for. Without names, that is all of it.
pub fn judge(workloads: &[Detail], names: &[String]) -> Outcome {
    let mut details: Vec<Detail> = workloads
        .iter()
        .filter(|it| names.is_empty() || it.workload.as_ref().is_some_and(|it| names.contains(it)))
        .cloned()
        .collect();
    let missing = names
        .iter()
        .filter(|name| !details.iter().any(|it| it.workload.as_ref() == Some(*name)));
    let missing: Vec<Detail> = missing
        .map(|name| Detail {
            name: name.split_once('/').map_or(name.as_str(), |it| it.1).into(),
            state: State::Down,
            message: t("Nicht vorhanden", "Does not exist").into(),
            link: None,
            workload: None,
        })
        .collect();
    details.extend(missing);
    if details.is_empty() {
        return Outcome::new(State::Unknown, t("Keine Workloads", "No workloads"));
    }
    let good = details.iter().filter(|it| it.state == State::Ok).count();
    let mut outcome = Outcome::new(
        State::worst(details.iter().map(|it| it.state)),
        match details.as_slice() {
            [only] => only.message.clone(),
            all => t(
                format!("{good} von {} Workloads bereit", all.len()),
                format!("{good} of {} workloads ready", all.len()),
            ),
        },
    );
    outcome.details = details;
    outcome
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::kubectl::tests::{remove, script};

    #[test]
    fn compares_ready_with_wanted_replicas() {
        let kubectl = script(
            "workloads",
            r#"cat <<'JSON'
{"items":[
 {"kind":"Deployment","metadata":{"name":"shop"},"spec":{"replicas":3},"status":{"readyReplicas":3}},
 {"kind":"Deployment","metadata":{"name":"idle"},"spec":{"replicas":0},"status":{}},
 {"kind":"StatefulSet","metadata":{"name":"db"},"spec":{"replicas":3},"status":{"readyReplicas":1}},
 {"kind":"DaemonSet","metadata":{"name":"agent"},"spec":{},"status":{"desiredNumberScheduled":4,"numberReady":0}}
]}
JSON"#,
        );
        let all = fetch(&kubectl, "c", "n").unwrap();
        remove(&kubectl);
        let states: Vec<_> = all.iter().map(|it| (it.name.as_str(), it.state)).collect();
        assert_eq!(
            states,
            [
                ("agent", State::Down),
                ("db", State::Warning),
                ("idle", State::Ok),
                ("shop", State::Ok)
            ]
        );
        assert_eq!(judge(&all, &[]).state, State::Down);
        assert_eq!(judge(&all, &[]).message, "2 of 4 workloads ready");
        let some = |names: &[&str]| {
            let names: Vec<_> = names.iter().map(ToString::to_string).collect();
            judge(&all, &names)
        };
        assert_eq!(some(&["deployment/shop"]).message, "3 of 3 ready");
        let warned = some(&["statefulset/db", "deployment/shop"]);
        assert_eq!((warned.state, warned.details.len()), (State::Warning, 2));
        assert_eq!(some(&["deployment/gone"]).state, State::Down);
        assert_eq!(judge(&[], &[]).state, State::Unknown);
    }
}
