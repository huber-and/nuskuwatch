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

//! Lets NuskuBoard open a page on the computer. It only names an entry; the address comes from the computer's own
//! configuration. A code that both sides know proves who asks. It never travels, and nothing else is worth hiding.
//!
//! The computer greets with a number that is used once. The answer is a line with a signature over both, so a line
//! that somebody has recorded is of no use later.

use std::future::Future;
use std::time::Duration;

use aws_lc_rs::{hmac, rand};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use crate::lang::t;

pub const PORT: u16 = 47631;
const GREETING: &str = "NuskuWatch 1 ";
const PATIENCE: Duration = Duration::from_secs(5);
/// One after another is answered, so nobody may keep the others waiting.
const SHORT: Duration = Duration::from_secs(2);
/// Much longer than any line that makes sense.
const LONGEST: u64 = 2048;
/// Without those that look like others.
const LETTERS: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// 80 bits: too many to try, also with a recorded line at hand.
const LENGTH: usize = 16;

/// What to open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "open", rename_all = "camelCase")]
pub enum Request {
    /// The page behind an entry.
    Link { id: String },
    /// Its dashboard, for the last `span` seconds.
    Dashboard { id: String, span: i64 },
}

#[derive(Serialize, Deserialize)]
struct Answer {
    error: Option<String>,
}

/// Such as `7K2M-Q4RT-9XWB-03HE`.
pub fn new_code() -> String {
    let mut bytes = [0; LENGTH];
    rand::fill(&mut bytes).expect("random numbers");
    let letters: Vec<_> = bytes
        .iter()
        .map(|it| char::from(LETTERS[usize::from(it % 32)]))
        .collect();
    let groups: Vec<String> = letters.chunks(4).map(|it| it.iter().collect()).collect();
    groups.join("-")
}

/// As typed by hand: with or without lines, in small letters, with an O for a zero.
fn key(code: &str) -> Result<hmac::Key, String> {
    let letters = code.chars().filter(char::is_ascii_alphanumeric);
    let plain: String = letters
        .map(|it| match it.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            other => other,
        })
        .collect();
    if plain.len() != LENGTH {
        return Err(t(
            "Der Code für den Computer hat 16 Zeichen",
            "The code for the computer has 16 characters",
        )
        .into());
    }
    Ok(hmac::Key::new(hmac::HMAC_SHA256, plain.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let pairs = hex.as_bytes().chunks(2);
    pairs
        .map(|it| u8::from_str_radix(std::str::from_utf8(it).ok()?, 16).ok())
        .collect()
}

async fn line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(LONGEST))
        .read_line(&mut line)
        .await?;
    Ok(line.trim_end().into())
}

/// Answers one after another until the task is stopped.
pub async fn serve<F: Future<Output = Result<(), String>>>(
    listener: TcpListener,
    code: &str,
    open: impl Fn(Request) -> F,
) -> Result<(), String> {
    let key = key(code)?;
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                // Whoever does not know the code or breaks off gets nothing.
                let _ = timeout(SHORT, answer(stream, &key, &open)).await;
            }
            // Such as too many open files.
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    }
}

async fn answer<F: Future<Output = Result<(), String>>>(
    mut stream: TcpStream,
    key: &hmac::Key,
    open: &impl Fn(Request) -> F,
) -> std::io::Result<()> {
    let mut once = [0; 16];
    rand::fill(&mut once).map_err(std::io::Error::other)?;
    let once = hex(&once);
    let greeting = format!("{GREETING}{once}\n");
    stream.write_all(greeting.as_bytes()).await?;
    let line = line(&mut stream).await?;
    let (signature, request) = line.split_once(' ').unwrap_or_default();
    let signed = format!("{once} {request}");
    let known = bytes(signature)
        .is_some_and(|signature| hmac::verify(key, signed.as_bytes(), &signature).is_ok());
    let error = if !known {
        Some(t("Der Code stimmt nicht", "The code is wrong").into())
    } else {
        match serde_json::from_str(request) {
            Ok(request) => open(request).await.err(),
            Err(_) => Some(other_version()),
        }
    };
    let answer = serde_json::to_string(&Answer { error })?;
    stream.write_all(format!("{answer}\n").as_bytes()).await?;
    stream.shutdown().await
}

fn other_version() -> String {
    t(
        "NuskuWatch und NuskuBoard passen nicht zusammen. Bitte beide aktualisieren.",
        "NuskuWatch and NuskuBoard do not go together. Please update both.",
    )
    .into()
}

/// Asks the computer `host` to open something.
pub async fn ask(host: &str, code: &str, request: &Request) -> Result<(), String> {
    ask_at(host, PORT, code, request).await
}

async fn ask_at(host: &str, port: u16, code: &str, request: &Request) -> Result<(), String> {
    let key = key(code)?;
    let asked = timeout(PATIENCE, async {
        let mut stream = TcpStream::connect((host, port)).await?;
        let greeting = line(&mut stream).await?;
        let Some(once) = greeting.strip_prefix(GREETING) else {
            return Ok(Err(other_version()));
        };
        let request = serde_json::to_string(request)?;
        let signature = hmac::sign(&key, format!("{once} {request}").as_bytes());
        let message = format!("{} {request}\n", hex(signature.as_ref()));
        stream.write_all(message.as_bytes()).await?;
        let answer: Answer = serde_json::from_str(&line(&mut stream).await?)?;
        Ok::<_, std::io::Error>(answer.error.map_or(Ok(()), Err))
    });
    asked.await.unwrap_or_else(|late| Err(late.into())).unwrap_or_else(|_| {
        Err(t(
            format!("{host} antwortet nicht. Läuft NuskuWatch dort, im selben Netz, und ist das Öffnen erlaubt?"),
            format!("{host} does not answer. Is NuskuWatch running there, in the same network, and may pages be opened?"),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    async fn computer(code: String) -> (u16, Arc<Mutex<Vec<Request>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        tokio::spawn(async move {
            let open = |request: Request| {
                let refuse = matches!(&request, Request::Link { id } if id == "none");
                seen.lock().unwrap().push(request);
                async move {
                    if refuse {
                        Err("no link".to_string())
                    } else {
                        Ok(())
                    }
                }
            };
            serve(listener, &code, open).await
        });
        (port, opened)
    }

    fn link(id: &str) -> Request {
        Request::Link { id: id.into() }
    }

    #[tokio::test]
    async fn opens_only_for_those_who_know_the_code() {
        let code = new_code();
        let (port, opened) = computer(code.clone()).await;
        let ask = async |code: &str, request| ask_at("127.0.0.1", port, code, &request).await;
        let typed = code.to_lowercase().replace('-', " ").replace('0', "o");
        ask(&typed, link("a")).await.unwrap();
        let charts = Request::Dashboard {
            id: "b".into(),
            span: 3600,
        };
        ask(&code, charts.clone()).await.unwrap();
        assert_eq!(ask(&code, link("none")).await, Err("no link".into()));
        assert!(ask(&new_code(), link("c")).await.is_err());
        assert!(ask("short", link("c")).await.is_err());
        assert_eq!(*opened.lock().unwrap(), [link("a"), charts, link("none")]);
    }

    #[tokio::test]
    async fn a_recorded_line_is_of_no_use() {
        let code = new_code();
        let (port, opened) = computer(code.clone()).await;
        let say = async |message: Option<String>| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let once = line(&mut stream).await.unwrap();
            let once = once.strip_prefix(GREETING).unwrap().to_string();
            let request = serde_json::to_string(&link("a")).unwrap();
            let signed = format!("{once} {request}");
            let signature = hmac::sign(&key(&code).unwrap(), signed.as_bytes());
            let message =
                message.unwrap_or_else(|| format!("{} {request}\n", hex(signature.as_ref())));
            stream.write_all(message.as_bytes()).await.unwrap();
            (message, line(&mut stream).await.unwrap())
        };
        let (recorded, answer) = say(None).await;
        assert_eq!(answer, r#"{"error":null}"#);
        assert_ne!(say(Some(recorded)).await.1, answer);
        for nonsense in ["\n", "é {}\n", "abc {}\n"] {
            assert_ne!(say(Some(nonsense.into())).await.1, answer);
        }
        assert_eq!(opened.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_code_can_be_read_aloud() {
        let code = new_code();
        assert_eq!(code.len(), LENGTH + 3);
        assert_ne!(code, new_code());
        assert!(!code.contains(['I', 'L', 'O', 'U']));
    }
}
