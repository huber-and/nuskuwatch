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

//! One module per kind of check. Each turns what it finds into an `Outcome`.

pub mod grafana;
pub mod http;
pub mod loki;
pub mod ping;
pub mod tcp;
pub mod tls;
pub mod workloads;

use std::net::UdpSocket;
use std::time::Duration;

use crate::lang::t;
use crate::state::{Outcome, State};

pub const TIMEOUT: Duration = Duration::from_secs(10);

/// Without a network nothing can be said about any server. Connecting a UDP socket only looks for a route and sends
/// nothing; the address is reserved for documentation.
pub fn offline() -> Option<Outcome> {
    let routed = |local: &str, remote: &str| {
        UdpSocket::bind(local).is_ok_and(|socket| socket.connect(remote).is_ok())
    };
    if routed("0.0.0.0:0", "192.0.2.1:9") || routed("[::]:0", "[2001:db8::1]:9") {
        return None;
    }
    Some(Outcome::new(
        State::Unknown,
        t("Kein Netzwerk", "No network"),
    ))
}
