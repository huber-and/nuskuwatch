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

//! On macOS and iPadOS any app may send a ping. Elsewhere that needs special rights, so it calls the `ping` of the system.

#[cfg(target_vendor = "apple")]
pub use apple::check;
#[cfg(not(target_vendor = "apple"))]
pub use program::check;

#[cfg(target_vendor = "apple")]
mod apple {
    use std::io::{Error, ErrorKind, Read, Write};
    use std::net::{SocketAddr, ToSocketAddrs};
    use std::time::{Duration, Instant};

    use aws_lc_rs::rand;
    use socket2::{Domain, Protocol, Socket, Type};

    use crate::checks::offline;
    use crate::lang::t;
    use crate::state::{Outcome, State};

    const PATIENCE: Duration = Duration::from_secs(5);

    /// Blocks for some seconds at most.
    pub fn check(host: &str) -> Outcome {
        let error = match reach(host) {
            Ok(time) => {
                return Outcome::new(State::Ok, t("Erreichbar", "Reachable")).latency(time);
            }
            Err(error) => error,
        };
        offline().unwrap_or_else(|| {
            let late = matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut);
            let text = if late {
                t("Keine Antwort", "No answer").into()
            } else {
                error.to_string()
            };
            Outcome::new(State::Down, text)
        })
    }

    fn reach(host: &str) -> Result<Duration, Error> {
        let addresses: Vec<_> = (host, 0).to_socket_addrs()?.collect();
        let address = addresses.iter().find(|it| it.is_ipv4());
        let address = address.or(addresses.first()).ok_or(ErrorKind::NotFound)?;
        ping(*address)
    }

    fn ping(address: SocketAddr) -> Result<Duration, Error> {
        let (domain, protocol, ask, answer) = if address.is_ipv4() {
            (Domain::IPV4, Protocol::ICMPV4, 8, 0)
        } else {
            (Domain::IPV6, Protocol::ICMPV6, 128, 129)
        };
        let mut socket = Socket::new(domain, Type::DGRAM, Some(protocol))?;
        socket.connect(&address.into())?;
        // Type, code, two bytes of checksum, then a number of our own that tells the answer from others.
        let mut packet = [0; 24];
        rand::fill(&mut packet[4..]).map_err(Error::other)?;
        packet[0] = ask;
        if address.is_ipv4() {
            // For IPv6 the system does it.
            let sum = checksum(&packet);
            packet[2..4].copy_from_slice(&sum.to_be_bytes());
        }
        let start = Instant::now();
        socket.write_all(&packet)?;
        let mut buffer = [0; 512];
        loop {
            let left = PATIENCE.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            socket.set_read_timeout(Some(left))?;
            let length = socket.read(&mut buffer)?;
            let mut received = &buffer[..length];
            // With IPv4 the header of the packet comes along.
            if address.is_ipv4() && received.first().is_some_and(|it| it >> 4 == 4) {
                let header = usize::from(received[0] & 15) * 4;
                received = received.get(header..).unwrap_or_default();
            }
            if received.first() == Some(&answer) && received.get(4..24) == Some(&packet[4..]) {
                return Ok(start.elapsed());
            }
        }
    }

    fn checksum(packet: &[u8]) -> u16 {
        let words = packet.chunks(2);
        let mut sum: u32 = words
            .map(|it| u32::from(it[0]) << 8 | u32::from(*it.get(1).unwrap_or(&0)))
            .sum();
        while sum > 0xffff {
            sum = (sum & 0xffff) + (sum >> 16);
        }
        !(sum as u16)
    }
}

#[cfg(any(test, not(target_vendor = "apple")))]
#[cfg_attr(target_vendor = "apple", allow(dead_code))]
mod program {
    use std::process::Command;
    use std::time::Duration;

    use crate::checks::offline;
    use crate::lang::t;
    use crate::process;
    use crate::state::{Outcome, State};

    /// Blocks for some seconds at most.
    pub fn check(host: &str) -> Outcome {
        let mut command = Command::new("ping");
        if cfg!(windows) {
            command.args(["-n", "1", "-w", "5000"]);
        } else {
            // Without -t or -w it would wait on its own terms; the time limit below ends it.
            command.args(["-c", "1"]);
        }
        command.arg(host);
        let finished = match process::run(command, Duration::from_secs(6)) {
            Ok(finished) => finished,
            Err(error) => return Outcome::new(State::Unknown, format!("ping: {error}")),
        };
        // On Windows, "host unreachable" counts as success. Only an answer has a time.
        let answered = finished
            .filter(|it| it.status.success())
            .filter(|it| time(&it.stdout).is_some());
        match answered {
            Some(it) => {
                let outcome = Outcome::new(State::Ok, t("Erreichbar", "Reachable"));
                match time(&it.stdout) {
                    Some(time) => outcome.latency(time),
                    None => outcome,
                }
            }
            None => offline()
                .unwrap_or_else(|| Outcome::new(State::Down, t("Keine Antwort", "No answer"))),
        }
    }

    /// From `time=12.3 ms`, `time<1ms` or, in German, `Zeit=12ms`. The summary has a space after the sign.
    pub fn time(output: &str) -> Option<Duration> {
        output.lines().find_map(|line| {
            let before = &line[..line.rfind("ms")?];
            let number = before.trim_end().rsplit(['=', '<']).next()?;
            let millis: f64 = number.replace(',', ".").parse().ok()?;
            Duration::try_from_secs_f64(millis / 1000.0).ok()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::check;
    use super::program::time;
    use crate::state::State;

    #[test]
    fn reads_the_time_in_every_form() {
        for (line, millis) in [
            (
                "64 bytes from 1.1.1.1: icmp_seq=0 ttl=58 time=12.345 ms",
                12,
            ),
            ("Reply from 1.1.1.1: bytes=32 time<1ms TTL=58", 1),
            ("Antwort von 1.1.1.1: Bytes=32 Zeit=14ms TTL=58", 14),
            ("Reply from ::1: time<1ms", 1),
            ("16 bytes from ::1, icmp_seq=0 hlim=64 time=2.166 ms", 2),
        ] {
            assert_eq!(time(line).unwrap().as_millis(), millis, "{line}");
        }
        for other in [
            "Request timed out.",
            "    Minimum = 0ms, Maximum = 0ms, Average = 0ms",
            "round-trip min/avg/max/stddev = 0.166/0.166/0.166/0.000 ms",
        ] {
            assert_eq!(time(other), None, "{other}");
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn reaches_this_computer() {
        assert_eq!(check("127.0.0.1").state, State::Ok);
        assert_eq!(check("::1").state, State::Ok);
    }
}
