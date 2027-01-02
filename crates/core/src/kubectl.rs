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

//! Reads from clusters through the installed `kubectl`, which also takes care of signing in. Only `get` and
//! `config view` are ever called.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use reqwest::Url;
use serde_json::{json, Value};

use crate::lang::t;
use crate::process::{self, expand_home};

/// Longer than a server that answers needs for the three lists. Then kubectl waits for the user or for a dead server.
const TIMEOUT: Duration = Duration::from_secs(45);

/// Apps started from the Finder do not get the `PATH` of the shell.
const USUAL_FOLDERS: [&str; 8] = [
    "/opt/homebrew/bin",
    "/usr/local/bin",
    "~/.rd/bin",
    "~/.docker/bin",
    "~/.local/bin",
    "~/bin",
    "~/.asdf/shims",
    "~/google-cloud-sdk/bin",
];

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// Probably nobody is signed in. Asking again could open one browser window after another.
    SignIn(String),
    Other(String),
}

impl Problem {
    pub fn text(self) -> String {
        match self {
            Self::SignIn(text) | Self::Other(text) => text,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kubectl {
    /// Both are empty for the default.
    pub program: String,
    pub kubeconfig: String,
}

impl Kubectl {
    /// The contexts of the kubeconfig with the namespace each one starts in.
    pub fn contexts(&self) -> Result<Value, String> {
        // Without --raw, kubectl leaves the credentials out.
        let args = ["config", "view", "--output=json"].map(String::from);
        contexts_in(&self.run(&args).map_err(Problem::text)?)
    }

    /// The address of the server behind a context. None if a proxy leads to it.
    pub fn server(&self, context: &str) -> Option<Url> {
        let args = ["config", "view", "--minify", "--output=json"].map(String::from);
        let context = format!("--context={context}");
        let config = self.run(&[&args[..], &[context]].concat()).ok()?;
        let config: Value = serde_json::from_str(&config).ok()?;
        let cluster = &config["clusters"][0]["cluster"];
        if cluster["proxy-url"]
            .as_str()
            .is_some_and(|it| !it.is_empty())
        {
            return None;
        }
        Url::parse(cluster["server"].as_str()?).ok()
    }

    pub fn namespaces(&self, context: &str) -> Result<Vec<String>, String> {
        let table = self
            .run(&reading(context, None, "namespaces", "--no-headers"))
            .map_err(Problem::text)?;
        let names = table.lines().filter_map(|l| l.split_whitespace().next());
        Ok(names.map(String::from).collect())
    }

    /// The items of a list.
    pub fn list(&self, context: &str, namespace: &str, what: &str) -> Result<Vec<Value>, Problem> {
        let output = self.run(&reading(context, Some(namespace), what, "--output=json"))?;
        let mut list: Value =
            serde_json::from_str(&output).map_err(|error| Problem::Other(error.to_string()))?;
        match list["items"].take() {
            Value::Array(items) => Ok(items),
            _ => Ok(Vec::new()),
        }
    }

    fn run(&self, args: &[String]) -> Result<String, Problem> {
        let command = self.command(args).map_err(Problem::Other)?;
        let finished = process::run_with_helpers(command, TIMEOUT)
            .map_err(|error| Problem::Other(format!("kubectl: {error}")))?;
        let Some(finished) = finished else {
            return Err(Problem::SignIn(
                t(
                    "kubectl antwortet nicht. Ist eine Anmeldung nötig?",
                    "kubectl does not answer. Does it need you to sign in?",
                )
                .into(),
            ));
        };
        if finished.status.success() {
            return Ok(finished.stdout);
        }
        let problem = message(&finished.stderr);
        Err(if needs_sign_in(&finished.stderr) {
            Problem::SignIn(problem)
        } else {
            Problem::Other(problem)
        })
    }

    fn command(&self, args: &[String]) -> Result<Command, String> {
        let mut folders: Vec<PathBuf> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
            // An empty one would be the folder the app was started in, and anybody may have put a program there.
            .filter(|it| it.is_absolute())
            .collect();
        if cfg!(unix) {
            folders.extend(USUAL_FOLDERS.map(expand_home));
        }
        let name = format!("kubectl{}", env::consts::EXE_SUFFIX);
        let program = process::find(
            "kubectl",
            &self.program,
            folders.iter().map(|folder| folder.join(&name)),
        )?;
        // Plugins that sign in often lie beside kubectl.
        folders.extend(program.parent().map(Path::to_path_buf));
        let mut command = Command::new(program);
        command
            .args(args)
            .env("PATH", env::join_paths(&folders).unwrap_or_default());
        if !self.kubeconfig.trim().is_empty() {
            command.env("KUBECONFIG", config_paths(self.kubeconfig.trim())?);
        }
        Ok(command)
    }
}

fn reading(context: &str, namespace: Option<&str>, what: &str, output: &str) -> Vec<String> {
    let mut args = vec!["get".into(), what.into(), output.into()];
    args.push(format!("--context={context}"));
    args.extend(namespace.map(|namespace| format!("--namespace={namespace}")));
    args.push("--request-timeout=10s".into());
    args
}

fn contexts_in(config: &str) -> Result<Value, String> {
    let config: Value = serde_json::from_str(config).map_err(|error| error.to_string())?;
    let contexts: Vec<Value> = config["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let namespace = entry["context"]["namespace"].as_str();
            json!({ "name": entry["name"], "namespace": namespace.unwrap_or("default") })
        })
        .collect();
    Ok(json!({ "current": config["current-context"], "contexts": contexts }))
}

fn needs_sign_in(stderr: &str) -> bool {
    let stderr = stderr.to_lowercase();
    [
        "getting credentials",
        "unauthorized",
        "must be logged in",
        "provide credentials",
        "token has expired",
        "token is expired",
    ]
    .iter()
    .any(|sign| stderr.contains(sign))
}

/// The start of what kubectl reports, without its internal log lines such as `E1216 11:40:00.123 …`.
fn message(stderr: &str) -> String {
    let is_log = |line: &str| {
        let mut chars = line.chars();
        matches!(chars.next(), Some('E' | 'W' | 'I'))
            && line.len() > 5
            && chars.take(4).all(|c| c.is_ascii_digit())
    };
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !is_log(line))
        .take(2)
        .collect();
    if lines.is_empty() {
        "kubectl failed".into()
    } else {
        lines.join(" ")
    }
}

/// Several files are separated as in `KUBECONFIG`. kubectl itself says nothing about a missing one.
fn config_paths(configured: &str) -> Result<OsString, String> {
    let paths: Vec<PathBuf> = env::split_paths(configured)
        .map(|path| expand_home(&path.to_string_lossy()))
        .collect();
    if let Some(missing) = paths.iter().find(|path| !path.is_file()) {
        return Err(format!("kubeconfig not found: {}", missing.display()));
    }
    env::join_paths(paths).map_err(|error| error.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn reads_contexts() {
        let config = r#"{"current-context":"b","contexts":[
            {"name":"a","context":{"cluster":"x","namespace":"shop"}},{"name":"b","context":{"cluster":"y"}}]}"#;
        let expected = json!({"current":"b","contexts":[
            {"name":"a","namespace":"shop"},{"name":"b","namespace":"default"}]});
        assert_eq!(contexts_in(config).unwrap(), expected);
        // What kubectl prints without any kubeconfig.
        let empty = r#"{"contexts":null,"current-context":""}"#;
        assert_eq!(
            contexts_in(empty).unwrap(),
            json!({"current":"","contexts":[]})
        );
    }

    #[test]
    fn reports_the_message_and_not_the_log() {
        let refused = "E1216 11:40:00.123456   123 memcache.go:265] \"Unhandled Error\"\n\
            The connection to the server 127.0.0.1:1 was refused\n";
        assert_eq!(
            message(refused),
            "The connection to the server 127.0.0.1:1 was refused"
        );
        assert_eq!(message("\n"), "kubectl failed");
    }

    #[test]
    fn names_what_is_missing() {
        let call = |program: &str, kubeconfig: &str| {
            let kubectl = Kubectl {
                program: program.into(),
                kubeconfig: kubeconfig.into(),
            };
            kubectl.contexts().unwrap_err()
        };
        assert!(call("/no/kubectl", "").contains("/no/kubectl"));
        let program = env::current_exe().unwrap();
        assert!(call(program.to_str().unwrap(), "/no/config").contains("/no/config"));
    }

    /// A `kubectl` that is a script.
    #[cfg(unix)]
    pub fn script(name: &str, body: &str) -> Kubectl {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let folder = env::temp_dir().join(format!("nuskuwatch-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("kubectl");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        Kubectl {
            program: path.to_str().unwrap().into(),
            kubeconfig: String::new(),
        }
    }

    #[cfg(unix)]
    pub fn remove(kubectl: &Kubectl) {
        std::fs::remove_dir_all(Path::new(&kubectl.program).parent().unwrap()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn tells_a_missing_sign_in_from_other_problems() {
        let answer = |name: &str, text: &str| {
            let kubectl = script(name, &format!("echo '{text}' >&2; exit 1"));
            let problem = kubectl.list("c", "n", "pods").unwrap_err();
            remove(&kubectl);
            problem
        };
        let text = "error: You must be logged in to the server (Unauthorized)";
        assert_eq!(answer("signin", text), Problem::SignIn(text.into()));
        let text = "Error from server (Forbidden): no";
        assert_eq!(answer("forbidden", text), Problem::Other(text.into()));
    }

    #[cfg(unix)]
    #[test]
    fn passes_context_namespace_and_path() {
        let kubectl = script(
            "args",
            r#"[ "$*" = "get pods --output=json --context=my ctx --namespace=shop --request-timeout=10s" ] || exit 1
case "$PATH" in */opt/homebrew/bin*) echo '{"items":[1]}';; esac"#,
        );
        assert_eq!(kubectl.list("my ctx", "shop", "pods").unwrap(), [json!(1)]);
        remove(&kubectl);
    }
}
