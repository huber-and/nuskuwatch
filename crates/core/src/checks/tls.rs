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

//! Looks at the certificate of a server. Nothing is sent after the handshake.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use x509_parser::parse_x509_certificate;

use super::{tcp, TIMEOUT};
use crate::lang::t;
use crate::state::{Outcome, State};

const DAY: i64 = 24 * 60 * 60;

/// Trusts what the system trusts, so also the certificates of a company.
pub async fn check(host: &str, port: u16, warn_days: u32) -> Outcome {
    match rustls_platform_verifier::Verifier::new(Arc::new(aws_lc_rs::default_provider())) {
        Ok(verifier) => check_with(host, port, warn_days, Arc::new(verifier)).await,
        Err(error) => Outcome::new(State::Unknown, error.to_string()),
    }
}

/// Whether there is a server at all, whatever its certificate is worth.
pub async fn answers(host: &str, port: u16) -> bool {
    let provider = Arc::new(aws_lc_rs::default_provider());
    match rustls_platform_verifier::Verifier::new(provider) {
        Ok(verifier) => shake_hands(host, port, Arc::new(verifier)).await.is_ok(),
        Err(_) => false,
    }
}

async fn check_with(
    host: &str,
    port: u16,
    warn_days: u32,
    verifier: Arc<dyn ServerCertVerifier>,
) -> Outcome {
    let (seen, latency) = match shake_hands(host, port, verifier).await {
        Ok(found) => found,
        Err(outcome) => return *outcome,
    };
    let now = UnixTime::now().as_secs() as i64;
    judge(&seen, now, warn_days).latency(latency)
}

async fn shake_hands(
    host: &str,
    port: u16,
    verifier: Arc<dyn ServerCertVerifier>,
) -> Result<(Seen, Duration), Box<Outcome>> {
    let name = match ServerName::try_from(host.to_string()) {
        Ok(name) => name,
        Err(error) => return Err(Box::new(Outcome::new(State::Unknown, error.to_string()))),
    };
    let start = Instant::now();
    let stream = tcp::connect(host, port).await?;
    let recorder = Arc::new(Recorder {
        verifier,
        seen: Mutex::default(),
    });
    let config = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("the provider supports the default versions")
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let handshake = TlsConnector::from(Arc::new(config)).connect(name, stream);
    let handshake = timeout(TIMEOUT, handshake).await;
    let latency = start.elapsed();

    // A server that asks for a certificate of the client ends the handshake, but its own is known by then.
    let Some(seen) = recorder.seen.lock().unwrap().take() else {
        let error = match handshake {
            Ok(Ok(_)) => t("Kein Zertifikat", "No certificate").into(),
            Ok(Err(error)) => error.to_string(),
            Err(_) => t("Keine Antwort", "No answer").to_string(),
        };
        return Err(Box::new(Outcome::new(State::Down, error)));
    };
    Ok((seen, latency))
}

struct Seen {
    /// Seconds since 1970.
    not_after: Option<i64>,
    problem: Option<Error>,
}

fn judge(seen: &Seen, now: i64, warn_days: u32) -> Outcome {
    let days = seen.not_after.map(|end| (end - now).div_euclid(DAY));
    let expired = matches!(
        seen.problem,
        Some(Error::InvalidCertificate(
            CertificateError::Expired | CertificateError::ExpiredContext { .. }
        ))
    );
    match (days, &seen.problem) {
        (Some(days), _) if days < 0 => Outcome::new(
            State::Down,
            t(
                format!("Zertifikat seit {} Tagen abgelaufen", -days),
                format!("Certificate expired {} days ago", -days),
            ),
        ),
        (_, Some(_)) if expired => Outcome::new(
            State::Down,
            t(
                "Ein Zertifikat der Kette ist abgelaufen",
                "A certificate of the chain has expired",
            ),
        ),
        (_, Some(problem)) => Outcome::new(
            State::Down,
            t(
                format!("Zertifikat ungültig: {problem}"),
                format!("Certificate invalid: {problem}"),
            ),
        ),
        (Some(days), None) => Outcome::new(
            if days < i64::from(warn_days) {
                State::Warning
            } else {
                State::Ok
            },
            t(
                format!("Zertifikat noch {days} Tage gültig"),
                format!("Certificate valid for {days} more days"),
            ),
        ),
        (None, None) => Outcome::new(
            State::Unknown,
            t("Zertifikat nicht lesbar", "Certificate not readable"),
        ),
    }
}

/// Accepts every certificate, but keeps what the real check said. Safe only because the connection carries nothing.
#[derive(Debug)]
struct Recorder {
    verifier: Arc<dyn ServerCertVerifier>,
    seen: Mutex<Option<Seen>>,
}

impl std::fmt::Debug for Seen {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.problem.fmt(formatter)
    }
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer,
        intermediates: &[CertificateDer],
        name: &ServerName,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let result = self
            .verifier
            .verify_server_cert(end_entity, intermediates, name, ocsp, now);
        *self.seen.lock().unwrap() = Some(Seen {
            not_after: parse_x509_certificate(end_entity)
                .ok()
                .map(|(_, certificate)| certificate.validity().not_after.timestamp()),
            problem: result.err(),
        });
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verifier
            .verify_tls12_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.verifier
            .verify_tls13_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.verifier.supported_verify_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
    use rustls::client::WebPkiServerVerifier;
    use rustls::pki_types::PrivatePkcs8KeyDer;
    use rustls::{RootCertStore, ServerConfig};
    use time::OffsetDateTime;
    use tokio::net::TcpListener;
    use tokio_rustls::TlsAcceptor;

    /// Checks a server whose certificate is valid for `days` more days and, if `trusted`, comes from a known authority.
    async fn outcome(days: i64, trusted: bool) -> Outcome {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let authority = || {
            let mut params = CertificateParams::new(vec![]).unwrap();
            params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
            let key = KeyPair::generate().unwrap();
            let certificate = params.self_signed(&key).unwrap();
            (certificate.der().clone(), Issuer::new(params, key))
        };
        let (root, issuer) = authority();
        let mut params = CertificateParams::new(vec!["localhost".into()]).unwrap();
        let now = OffsetDateTime::now_utc();
        params.not_before = now - time::Duration::days(100);
        params.not_after = now + time::Duration::days(days) + time::Duration::hours(1);
        let key = KeyPair::generate().unwrap();
        let certificate = params.signed_by(&key, &issuer).unwrap();

        let mut roots = RootCertStore::empty();
        roots
            .add(if trusted { root } else { authority().0 })
            .unwrap();
        let verifier =
            WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                .build()
                .unwrap();
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate.der().clone()],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            // `localhost` may be tried on ::1 first, which nobody listens on.
            let (stream, _) = listener.accept().await.unwrap();
            let _ = TlsAcceptor::from(Arc::new(config)).accept(stream).await;
        });
        check_with("localhost", port, 21, verifier).await
    }

    #[tokio::test]
    async fn judges_the_time_left_and_the_chain() {
        let valid = outcome(60, true).await;
        assert_eq!(valid.state, State::Ok, "{}", valid.message);
        assert!(valid.message.contains("60 more days"), "{}", valid.message);
        assert_eq!(outcome(5, true).await.state, State::Warning);
        let expired = outcome(-3, true).await;
        assert_eq!(expired.state, State::Down);
        assert!(expired.message.contains("expired"), "{}", expired.message);
        let unknown = outcome(60, false).await;
        assert_eq!(unknown.state, State::Down);
        assert!(unknown.message.contains("invalid"), "{}", unknown.message);
    }
}
