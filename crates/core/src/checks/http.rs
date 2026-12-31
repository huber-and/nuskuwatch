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

//! Asks a web address and compares the answer with what is expected.

use std::error::Error;
use std::time::{Duration, Instant};

use reqwest::{redirect, Client, Method, Response};
use serde_json::Value;

use super::{offline, TIMEOUT};
use crate::config::{status_ranges, Auth, Http};
use crate::lang::t;
use crate::state::{Outcome, State};

/// Enough for any health page.
const MAX_BODY: usize = 1 << 20;

/// Every check gets a client of its own, so that the time includes the connection.
pub fn client(follow: bool, timeout: Duration) -> Result<Client, String> {
    let redirects = if follow {
        redirect::Policy::limited(5)
    } else {
        redirect::Policy::none()
    };
    Client::builder()
        .user_agent(concat!("NuskuWatch/", env!("CARGO_PKG_VERSION")))
        .redirect(redirects)
        // The address may hold a token, which is none of the next server's business.
        .referer(false)
        .timeout(timeout)
        .build()
        .map_err(|error| reason(&error))
}

pub async fn check(http: &Http, secret: Option<&str>) -> Outcome {
    let expected = if http.status.trim().is_empty() {
        vec![(200, 299)]
    } else {
        match status_ranges(&http.status) {
            Ok(ranges) => ranges,
            Err(error) => return Outcome::new(State::Unknown, error),
        }
    };
    if http.auth != Auth::None && secret.is_none() {
        return Outcome::new(
            State::Unknown,
            t("Die Zugangsdaten fehlen", "The credentials are missing"),
        );
    }
    let follow = !http.off && !expected.iter().any(|(from, to)| *from < 400 && *to >= 300);
    let method = if http.head { Method::HEAD } else { Method::GET };
    let request = match client(follow, TIMEOUT) {
        Ok(client) => client.request(method, &http.url),
        Err(error) => return Outcome::new(State::Unknown, error),
    };
    let request = match http.auth {
        Auth::None => request,
        Auth::Bearer => request.bearer_auth(secret.unwrap_or_default()),
        Auth::Basic => request.basic_auth(&http.user, secret),
    };

    let start = Instant::now();
    let answer = async {
        let mut response = request.send().await?;
        let body = read(&mut response).await?;
        Ok::<_, reqwest::Error>((response.status().as_u16(), body))
    };
    let (status, body) = match answer.await {
        Ok(answer) => answer,
        Err(error) => {
            return offline().unwrap_or_else(|| {
                let reason = reason(&error);
                if http.off {
                    turned_off(&reason)
                } else {
                    Outcome::new(State::Down, reason)
                }
            });
        }
    };
    let latency = start.elapsed();
    if http.off {
        // What stands in front of the application still answers, but only with an error.
        return if status >= 500 {
            turned_off(&format!("HTTP {status}"))
        } else {
            let message = t(
                format!("Sollte abgeschaltet sein, antwortet aber: HTTP {status}"),
                format!("Should be off, but answers: HTTP {status}"),
            );
            Outcome::new(State::Down, message).latency(latency)
        };
    }

    let slow = http.slow_ms > 0 && latency.as_millis() > u128::from(http.slow_ms);
    let outcome = if !expected
        .iter()
        .any(|(from, to)| (*from..=*to).contains(&status))
    {
        Outcome::new(State::Down, format!("HTTP {status}"))
    } else if let Err(error) = compare(http, &body) {
        Outcome::new(State::Down, error)
    } else if slow {
        Outcome::new(State::Warning, t("Langsame Antwort", "Slow answer"))
    } else {
        Outcome::new(State::Ok, format!("HTTP {status}"))
    };
    outcome.latency(latency)
}

fn turned_off(reason: &str) -> Outcome {
    let word = t("Abgeschaltet", "Turned off");
    Outcome::new(State::Ok, format!("{word} ({reason})"))
}

async fn read(response: &mut Response) -> reqwest::Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() >= MAX_BODY {
            break;
        }
    }
    Ok(body)
}

fn compare(http: &Http, body: &[u8]) -> Result<(), String> {
    if http.head {
        return Ok(());
    }
    if !http.contains.is_empty() && !String::from_utf8_lossy(body).contains(&http.contains) {
        return Err(t(
            format!("„{}“ fehlt in der Antwort", http.contains),
            format!("\"{}\" is missing in the answer", http.contains),
        ));
    }
    if http.json_path.is_empty() {
        return Ok(());
    }
    let json: Value = serde_json::from_slice(body)
        .map_err(|_| t("Die Antwort ist kein JSON", "The answer is not JSON"))?;
    let found = http
        .json_path
        .split('.')
        .try_fold(&json, |value, key| match value {
            Value::Array(items) => items.get(key.parse::<usize>().ok()?),
            _ => value.get(key),
        });
    let found = match found {
        Some(Value::String(text)) => text.clone(),
        Some(value) => value.to_string(),
        None => t("nichts", "nothing").into(),
    };
    if found == http.json_value {
        return Ok(());
    }
    let short: String = found.chars().take(80).collect();
    Err(format!("{} = {short}", http.json_path))
}

/// The innermost cause says the most. The address stays out, because it may hold more than others should read.
pub fn reason(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        return t("Keine Antwort", "No answer").into();
    }
    let mut cause: &dyn Error = match error.source() {
        Some(source) => source,
        None if error.is_redirect() => {
            return t("Zu viele Umleitungen", "Too many redirects").into()
        }
        None => return t("Die Anfrage ist fehlgeschlagen", "The request failed").into(),
    };
    while let Some(inner) = cause.source() {
        cause = inner;
    }
    cause.to_string()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;

    /// Answers one request after another and passes on what it was asked.
    pub fn serve(answers: Vec<(&'static str, String)>) -> (String, mpsc::Receiver<String>) {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (sender, requests) = mpsc::channel();
        thread::spawn(move || {
            for (status, body) in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 1024];
                while !request.windows(4).any(|it| it == b"\r\n\r\n") {
                    let read = stream.read(&mut buffer).unwrap();
                    request.extend_from_slice(&buffer[..read]);
                }
                let _ = sender.send(String::from_utf8(request).unwrap());
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (address, requests)
    }

    async fn state(status: &'static str, body: &str, change: impl FnOnce(&mut Http)) -> State {
        let (url, _requests) = serve(vec![(status, body.into())]);
        let mut http = Http {
            url,
            ..Http::default()
        };
        change(&mut http);
        check(&http, Some("s3cret")).await.state
    }

    #[tokio::test]
    async fn compares_status_text_and_json() {
        let health = r#"{"status":"UP","parts":[{"n":1}]}"#;
        assert_eq!(state("200 OK", health, |_| ()).await, State::Ok);
        assert_eq!(state("503 X", health, |_| ()).await, State::Down);
        let status = |text: &'static str| move |http: &mut Http| http.status = text.into();
        assert_eq!(state("401 X", "", status("200,401")).await, State::Ok);
        assert_eq!(
            state("302 X\r\nLocation: /gone", "", status("302")).await,
            State::Ok
        );
        let contains = |text: &'static str| move |http: &mut Http| http.contains = text.into();
        assert_eq!(state("200 OK", health, contains("UP")).await, State::Ok);
        assert_eq!(state("200 OK", health, contains("no")).await, State::Down);
        let json = |path: &'static str, value: &'static str| {
            move |http: &mut Http| {
                http.json_path = path.into();
                http.json_value = value.into();
            }
        };
        assert_eq!(
            state("200 OK", health, json("status", "UP")).await,
            State::Ok
        );
        assert_eq!(
            state("200 OK", health, json("parts.0.n", "1")).await,
            State::Ok
        );
        assert_eq!(
            state("200 OK", health, json("status", "OK")).await,
            State::Down
        );
        assert_eq!(
            state("200 OK", "<p>", json("status", "UP")).await,
            State::Down
        );
    }

    #[tokio::test]
    async fn what_is_off_on_purpose_must_not_answer() {
        let off = |http: &mut Http| http.off = true;
        assert_eq!(state("503 X", "", off).await, State::Ok);
        assert_eq!(state("200 OK", "", off).await, State::Down);
        assert_eq!(
            state("302 X\r\nLocation: /login", "", off).await,
            State::Down
        );
        let http = Http {
            url: "http://127.0.0.1:1".into(),
            off: true,
            ..Http::default()
        };
        assert_eq!(check(&http, None).await.state, State::Ok);
    }

    #[tokio::test]
    async fn sends_credentials_only_when_asked_to() {
        let (url, requests) = serve(vec![("200 OK", String::new()), ("200 OK", String::new())]);
        let mut http = Http {
            url,
            ..Http::default()
        };
        check(&http, Some("s3cret")).await;
        assert!(!requests.recv().unwrap().contains("s3cret"));
        http.auth = Auth::Bearer;
        assert_eq!(check(&http, None).await.state, State::Unknown);
        check(&http, Some("s3cret")).await;
        assert!(requests.recv().unwrap().contains("Bearer s3cret"));
    }

    #[tokio::test]
    async fn a_redirect_does_not_pass_on_the_address() {
        let (url, requests) = serve(vec![
            ("302 X\r\nLocation: /next", String::new()),
            ("200 OK", String::new()),
        ]);
        let http = Http {
            url: format!("{url}/?key=s3cret"),
            ..Http::default()
        };
        assert_eq!(check(&http, None).await.state, State::Ok);
        assert!(requests.recv().unwrap().contains("s3cret"));
        let second = requests.recv().unwrap();
        assert!(second.starts_with("GET /next "));
        assert!(!second.contains("s3cret"));
    }

    #[tokio::test]
    async fn gives_up_and_names_the_cause() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let url = format!("http://{}/?token=x", listener.local_addr().unwrap());
        let error = client(true, Duration::from_millis(200))
            .unwrap()
            .get(&url)
            .send()
            .await
            .unwrap_err();
        assert_eq!(reason(&error), "No answer");
        drop(listener);
        let http = Http {
            url,
            ..Http::default()
        };
        let outcome = check(&http, None).await;
        assert!(outcome.state != State::Ok && !outcome.message.contains("token"));
    }
}
