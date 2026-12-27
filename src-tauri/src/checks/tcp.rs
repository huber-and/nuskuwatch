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

//! Opens a connection and closes it again.

use std::io::ErrorKind;
use std::time::Instant;

use tokio::net::TcpStream;
use tokio::time::timeout;

use super::{offline, TIMEOUT};
use crate::lang::t;
use crate::state::{Outcome, State};

pub async fn check(host: &str, port: u16) -> Outcome {
    let start = Instant::now();
    match connect(host, port).await {
        Ok(_) => Outcome::new(
            State::Ok,
            t(format!("Port {port} offen"), format!("Port {port} open")),
        )
        .latency(start.elapsed()),
        Err(outcome) => *outcome,
    }
}

pub async fn connect(host: &str, port: u16) -> Result<TcpStream, Box<Outcome>> {
    let error = match timeout(TIMEOUT, TcpStream::connect((host, port))).await {
        Ok(Ok(stream)) => return Ok(stream),
        Ok(Err(error)) if error.kind() == ErrorKind::ConnectionRefused => t(
            format!("Port {port} abgelehnt"),
            format!("Port {port} refused"),
        ),
        Ok(Err(error)) => error.to_string(),
        Err(_) => t("Keine Antwort", "No answer").into(),
    };
    let outcome = offline().unwrap_or_else(|| Outcome::new(State::Down, error));
    Err(Box::new(outcome))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tells_an_open_port_from_a_closed_one() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(check("127.0.0.1", port).await.state, State::Ok);
        drop(listener);
        assert_ne!(check("127.0.0.1", port).await.state, State::Ok);
    }
}
