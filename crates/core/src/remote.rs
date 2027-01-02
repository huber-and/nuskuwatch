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

//! The line between NuskuBoard and NuskuWatch. NuskuBoard calls and tells what it found, or asks to open a page. It only
//! names an entry for that; the address comes from the computer's own configuration.
//!
//! A code that both sides know protects it all. It never travels. The computer greets with a number that is used once,
//! the board adds another one, and from both with the code come the keys for one question and one answer. So nobody else
//! can read or change them, and a recorded line is of no use later.

use std::future::Future;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use aws_lc_rs::{hmac, rand};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::timeout;

use crate::lang::t;
use crate::sync::{News, Report};

pub const PORT: u16 = 47631;
/// The number goes up when the two would no longer understand each other. Both say it, so that both can tell the user.
const NAME: &str = "NuskuWatch ";
const GREETING: &str = "NuskuWatch 3 ";
/// The answer to whoever does not know the code.
const REFUSED: &str = "?";
const PATIENCE: Duration = Duration::from_secs(8);
/// So that nobody can keep the others waiting without the code.
const SHORT: Duration = Duration::from_secs(4);
const CALLS: usize = 16;
const CALLS_FROM_ONE: usize = 4;
/// Much longer than what is known about hundreds of entries.
const LONGEST: u64 = 8 * 1024 * 1024;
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

#[derive(Debug, Serialize, Deserialize)]
pub enum Message {
    Open(Request),
    Report(Report),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Opened,
    News(News),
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

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

fn bytes(hex: &str) -> Option<Vec<u8>> {
    let pairs = hex.as_bytes().chunks(2);
    pairs
        .map(|it| u8::from_str_radix(std::str::from_utf8(it).ok()?, 16).ok())
        .collect()
}

/// The key for one direction of one call. It is used once, so the nonce may always be the same.
fn once_key(code: &hmac::Key, call: &str, direction: &str) -> LessSafeKey {
    let bytes = hmac::sign(code, format!("{direction} {call}").as_bytes());
    let key = UnboundKey::new(&AES_256_GCM, bytes.as_ref()).expect("32 bytes");
    LessSafeKey::new(key)
}

fn seal(key: &LessSafeKey, text: String) -> String {
    let mut bytes = text.into_bytes();
    let nonce = Nonce::assume_unique_for_key([0; 12]);
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut bytes)
        .expect("a text of this length");
    hex(&bytes)
}

fn unseal(key: &LessSafeKey, sealed: &str) -> Option<String> {
    let mut bytes = bytes(sealed)?;
    let nonce = Nonce::assume_unique_for_key([0; 12]);
    let text = key.open_in_place(nonce, Aad::empty(), &mut bytes).ok()?;
    String::from_utf8(text.to_vec()).ok()
}

fn number() -> std::io::Result<String> {
    let mut number = [0; 16];
    rand::fill(&mut number).map_err(std::io::Error::other)?;
    Ok(hex(&number))
}

async fn line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut line = String::new();
    BufReader::new(stream.take(LONGEST))
        .read_line(&mut line)
        .await?;
    if line.len() as u64 >= LONGEST {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    Ok(line.trim_end().into())
}

/// Answers until the task is stopped. `refused` hears why somebody was turned away.
pub async fn serve<F>(
    listener: TcpListener,
    code: &str,
    hear: impl Fn(Message) -> F + Send + Sync + 'static,
    refused: impl Fn(String) + Send + Sync + 'static,
) -> Result<(), String>
where
    F: Future<Output = Result<Reply, String>> + Send + 'static,
{
    let shared = Arc::new((key(code)?, hear, refused));
    let mut tasks = JoinSet::new();
    let mut calls: Vec<Call> = Vec::new();
    loop {
        let Ok((stream, from)) = listener.accept().await else {
            // Such as too many open files.
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        let from = from.ip();
        while tasks.try_join_next().is_some() {}
        // Whoever has shown to know the code is not in the way any more.
        calls.retain(|it| !it.task.is_finished() && !it.known.load(Ordering::Relaxed));
        // The board has shown it within a moment. So the oldest one is the one that only wants to be in the way.
        let same = calls.iter().filter(|it| it.from == from).count();
        let oldest = if same >= CALLS_FROM_ONE {
            calls.iter().position(|it| it.from == from)
        } else {
            (calls.len() >= CALLS).then_some(0)
        };
        if let Some(oldest) = oldest {
            calls.remove(oldest).task.abort();
        }
        let known = Arc::new(AtomicBool::new(false));
        let (shared, shown) = (shared.clone(), known.clone());
        let task = tasks.spawn(async move {
            let (key, hear, refused) = &*shared;
            // Whoever breaks off gets nothing.
            let _ = answer(stream, key, &shown, hear, refused).await;
        });
        calls.push(Call { from, known, task });
    }
}

/// Somebody who has called.
struct Call {
    from: IpAddr,
    /// Whether it has shown that it knows the code.
    known: Arc<AtomicBool>,
    task: AbortHandle,
}

async fn answer<F: Future<Output = Result<Reply, String>>>(
    mut stream: TcpStream,
    code: &hmac::Key,
    known: &AtomicBool,
    hear: &impl Fn(Message) -> F,
    refused: &impl Fn(String),
) -> std::io::Result<()> {
    let own = number()?;
    let line = timeout(SHORT, async {
        let greeting = format!("{GREETING}{own}\n");
        stream.write_all(greeting.as_bytes()).await?;
        line(&mut stream).await
    });
    let line = line.await??;
    if line.is_empty() {
        return Ok(());
    }
    if line.starts_with(NAME) {
        refused(other_version());
        return Ok(());
    }
    let (other, sealed) = line.split_once(' ').unwrap_or_default();
    let call = format!("{own} {other}");
    let answer = match unseal(&once_key(code, &call, "ask"), sealed) {
        None => {
            refused(
                t(
                    "NuskuBoard hat einen anderen Code",
                    "NuskuBoard has another code",
                )
                .into(),
            );
            REFUSED.into()
        }
        Some(text) => {
            known.store(true, Ordering::Relaxed);
            let reply = match serde_json::from_str(&text) {
                Ok(message) => hear(message).await,
                Err(_) => Err(other_version()),
            };
            if let Err(error) = &reply {
                refused(error.clone());
            }
            let mut reply = serde_json::to_string(&reply)?;
            if !fits(&reply) {
                reply = serde_json::to_string(&Err::<Reply, _>(too_long()))?;
            }
            seal(&once_key(code, &call, "answer"), reply)
        }
    };
    timeout(SHORT, async {
        stream.write_all(format!("{answer}\n").as_bytes()).await?;
        stream.shutdown().await
    })
    .await?
}

/// Sealed, it is twice as long. Something else is in the line too.
fn fits(text: &str) -> bool {
    2 * text.len() as u64 + 1024 < LONGEST
}

fn too_long() -> String {
    t(
        "Die beiden Geräte haben sich zu viel zu sagen. Vielleicht meldet ein Server sehr viel auf einmal.",
        "The two devices have too much to tell. Maybe a server reports a lot at once.",
    )
    .into()
}

pub fn other_version() -> String {
    t(
        "NuskuWatch und NuskuBoard passen nicht zusammen. Bitte beide aktualisieren.",
        "NuskuWatch and NuskuBoard do not go together. Please update both.",
    )
    .into()
}

pub async fn ask(host: &str, code: &str, message: &Message) -> Result<Reply, String> {
    ask_at(host, PORT, code, message).await
}

async fn ask_at(host: &str, port: u16, code: &str, message: &Message) -> Result<Reply, String> {
    let key = key(code)?;
    let message = serde_json::to_string(message).map_err(|error| error.to_string())?;
    if !fits(&message) {
        return Err(too_long());
    }
    let asked = timeout(PATIENCE, async {
        let mut stream = TcpStream::connect((host, port)).await?;
        let greeting = line(&mut stream).await?;
        if greeting.is_empty() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let Some(other) = greeting.strip_prefix(GREETING) else {
            stream.write_all(format!("{GREETING}\n").as_bytes()).await?;
            return Ok(Err(other_version()));
        };
        let own = number()?;
        let call = format!("{other} {own}");
        let sealed = seal(&once_key(&key, &call, "ask"), message);
        stream
            .write_all(format!("{own} {sealed}\n").as_bytes())
            .await?;
        let answer = line(&mut stream).await?;
        if answer == REFUSED {
            return Ok(Err(t("Der Code stimmt nicht", "The code is wrong").into()));
        }
        let answer = unseal(&once_key(&key, &call, "answer"), &answer);
        let answer = answer.ok_or(std::io::ErrorKind::InvalidData)?;
        Ok::<Result<Reply, String>, std::io::Error>(
            serde_json::from_str(&answer).unwrap_or_else(|_| Err(other_version())),
        )
    });
    asked.await.unwrap_or_else(|late| Err(late.into())).unwrap_or_else(|_| {
        Err(t(
            format!("{host} antwortet nicht. Läuft NuskuWatch dort, im selben Netz, und ist NuskuBoard dort erlaubt?"),
            format!("{host} does not answer. Is NuskuWatch running there, in the same network, and is NuskuBoard allowed there?"),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    async fn computer(code: String) -> (u16, Arc<Mutex<Vec<Request>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let opened = Arc::new(Mutex::new(Vec::new()));
        let seen = opened.clone();
        tokio::spawn(async move {
            let hear = move |message: Message| {
                let reply = match message {
                    Message::Report(_) => Ok(Reply::News(News::default())),
                    Message::Open(Request::Link { id }) if id == "none" => Err("no link".into()),
                    Message::Open(request) => {
                        seen.lock().unwrap().push(request);
                        Ok(Reply::Opened)
                    }
                };
                async move { reply }
            };
            serve(listener, &code, hear, |_| ()).await
        });
        (port, opened)
    }

    fn link(id: &str) -> Request {
        Request::Link { id: id.into() }
    }

    #[tokio::test]
    async fn listens_only_to_those_who_know_the_code() {
        let code = new_code();
        let (port, opened) = computer(code.clone()).await;
        let say = async |code: &str, message| ask_at("127.0.0.1", port, code, &message).await;
        let typed = code.to_lowercase().replace('-', " ").replace('0', "o");
        let charts = Request::Dashboard {
            id: "b".into(),
            span: 3600,
        };
        for request in [link("a"), charts.clone()] {
            assert_eq!(say(&typed, Message::Open(request)).await, Ok(Reply::Opened));
        }
        let none = say(&code, Message::Open(link("none"))).await;
        assert_eq!(none, Err("no link".into()));
        let news = say(&code, Message::Report(Report::default())).await;
        assert_eq!(news, Ok(Reply::News(News::default())));
        let wrong = say(&new_code(), Message::Open(link("c"))).await;
        assert!(wrong.unwrap_err().contains("code"));
        assert!(say("short", Message::Open(link("c"))).await.is_err());
        assert_eq!(*opened.lock().unwrap(), [link("a"), charts]);
    }

    #[tokio::test]
    async fn a_recorded_line_is_of_no_use_and_says_nothing() {
        let code = new_code();
        let (port, opened) = computer(code.clone()).await;
        let say = async |message: Option<String>| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            let greeting = line(&mut stream).await.unwrap();
            let call = format!("{} 00", greeting.strip_prefix(GREETING).unwrap());
            let message = message.unwrap_or_else(|| {
                let text = serde_json::to_string(&Message::Open(link("secret"))).unwrap();
                let key = once_key(&key(&code).unwrap(), &call, "ask");
                format!("00 {}\n", seal(&key, text))
            });
            stream.write_all(message.as_bytes()).await.unwrap();
            (message, line(&mut stream).await.unwrap())
        };
        let (recorded, answer) = say(None).await;
        assert_ne!(answer, REFUSED);
        assert!(!recorded.contains("secret") && !recorded.contains(&hex(b"secret")));
        for line in [&recorded, "00 é\n", "00 abc\n", "00 \n"] {
            assert_eq!(say(Some(line.to_string())).await.1, REFUSED);
        }
        assert_eq!(opened.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn somebody_who_says_nothing_blocks_nobody() {
        let code = new_code();
        let (port, _) = computer(code.clone()).await;
        let mut silent = Vec::new();
        for _ in 0..3 * CALLS_FROM_ONE {
            silent.push(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
        }
        let message = Message::Report(Report::default());
        let asked = ask_at("127.0.0.1", port, &code, &message);
        let asked = timeout(Duration::from_secs(1), asked).await;
        assert!(asked.unwrap().is_ok());
    }

    #[tokio::test]
    async fn too_much_is_no_wrong_code() {
        let code = new_code();
        let (port, _) = computer(code.clone()).await;
        let id = "x".repeat(LONGEST as usize / 2);
        let message = Message::Open(Request::Link { id });
        let asked = ask_at("127.0.0.1", port, &code, &message).await;
        assert_eq!(asked, Err(too_long()));
    }

    #[tokio::test]
    async fn both_learn_that_the_versions_differ() {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (code, why) = (new_code(), heard.clone());
        tokio::spawn(async move {
            let hear = |_| async { Ok(Reply::Opened) };
            serve(listener, &code, hear, move |it| {
                why.lock().unwrap().push(it)
            })
            .await
        });
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        line(&mut stream).await.unwrap();
        stream.write_all(b"NuskuWatch 99 \n").await.unwrap();
        assert_eq!(line(&mut stream).await.unwrap(), "");
        assert_eq!(*heard.lock().unwrap(), [other_version()]);
    }

    #[test]
    fn a_code_can_be_read_aloud() {
        let code = new_code();
        assert_eq!(code.len(), LENGTH + 3);
        assert_ne!(code, new_code());
        assert!(!code.contains(['I', 'L', 'O', 'U']));
    }
}
