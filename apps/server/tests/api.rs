//! What a stranger, a revoked device or a broken client can do: nothing.
#![allow(clippy::unwrap_used)]

use std::{path::Path, sync::Arc};

use ed25519_dalek::SigningKey;
use enodia_core::{Error, ErrorCode};
use enodia_protocol::{
    Device, Envelope, Epoch, Header, SCHEMA, VersionVector,
    api::{Bootstrap, Challenge, ChallengeRequest, Page, Push, Token, TokenRequest},
    from_bytes, limits, sign_challenge, to_bytes,
};
use enodia_server::{App, Config, serve};
use reqwest::{Client, Response, StatusCode};
use uuid::Uuid;

struct Fixture {
    app: Arc<App>,
    url: String,
    audience: String,
    http: Client,
}

struct Keys {
    device: Device,
    signing: SigningKey,
}

impl Keys {
    fn new(seed: u8) -> Self {
        let signing = SigningKey::from_bytes(&[seed; 32]);
        Self {
            device: Device {
                id: Uuid::from_u128(u128::from(seed)),
                signing: signing.verifying_key().to_bytes(),
                exchange: [seed; 32],
            },
            signing,
        }
    }

    fn envelope(&self, entity: u128, sequence: u64, size: usize) -> Envelope {
        let mut version = VersionVector::default();
        version.set(self.device.id, sequence);
        let header = Header {
            op_id: Uuid::new_v4(),
            entity_id: Uuid::from_u128(entity),
            control: false,
            device_id: self.device.id,
            sequence,
            version,
            epoch: Epoch {
                number: 1,
                id: Uuid::from_u128(1),
            },
            schema: SCHEMA,
        };
        Envelope::sign(header, vec![7; size], &self.signing).unwrap()
    }
}

impl Fixture {
    async fn new(data: &Path, quota_mb: &str) -> Self {
        Self::with_proxy(data, quota_mb, false).await
    }

    async fn with_proxy(data: &Path, quota_mb: &str, behind_proxy: bool) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let audience = listener.local_addr().unwrap().to_string();
        let url = format!("http://{audience}");
        let config = Config::from_env(|name| match name {
            "ENODIA_DATA" => Some(data.to_str().unwrap().to_owned()),
            "ENODIA_PUBLIC_URL" => Some(url.clone()),
            "ENODIA_STORAGE_MB" => Some(quota_mb.to_owned()),
            "ENODIA_BEHIND_PROXY" if behind_proxy => Some("true".to_owned()),
            _ => None,
        })
        .unwrap();
        let app = App::new(config).await.unwrap();
        tokio::spawn(serve(app.clone(), listener, std::future::pending()));
        Self {
            app,
            url,
            audience,
            http: Client::new(),
        }
    }

    async fn post<T: serde::Serialize>(&self, path: &str, body: &T) -> Response {
        let request = self.http.post(format!("{}{path}", self.url)).json(body);
        request.send().await.unwrap()
    }

    async fn bootstrap(&self, keys: &Keys) -> Response {
        let body = Bootstrap {
            token: self.app.store.setup_token().unwrap_or_default(),
            device: keys.device.clone(),
        };
        self.post("/v1/bootstrap", &body).await
    }

    async fn challenge(&self, keys: &Keys) -> [u8; 32] {
        let body = ChallengeRequest {
            device_id: keys.device.id,
        };
        let response = self.post("/v1/auth/challenge", &body).await;
        response.json::<Challenge>().await.unwrap().challenge
    }

    async fn answer(&self, keys: &Keys, audience: &str, challenge: [u8; 32]) -> Response {
        let body = TokenRequest {
            device_id: keys.device.id,
            challenge,
            signature: sign_challenge(&keys.signing, audience, keys.device.id, &challenge),
        };
        self.post("/v1/auth/token", &body).await
    }

    async fn sign_in(&self, keys: &Keys) -> String {
        let challenge = self.challenge(keys).await;
        let response = self.answer(keys, &self.audience, challenge).await;
        let token: Token = response.json().await.unwrap();
        token.token.to_string()
    }

    async fn push(&self, token: &str, envelopes: Vec<Envelope>) -> Response {
        self.http
            .post(format!("{}/v1/sync/push", self.url))
            .bearer_auth(token)
            .body(to_bytes(&Push { envelopes }).unwrap())
            .send()
            .await
            .unwrap()
    }

    async fn pull(&self, token: &str, cursor: u64) -> Page {
        let response = self
            .http
            .get(format!("{}/v1/sync/pull?cursor={cursor}", self.url))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        from_bytes(&response.bytes().await.unwrap()).unwrap()
    }
}

async fn code(response: Response) -> ErrorCode {
    assert!(!response.status().is_success());
    response.json::<Error>().await.unwrap().code
}

#[tokio::test]
async fn nothing_works_without_signing_in() {
    let dir = tempfile::tempdir().unwrap();
    let server = Fixture::new(dir.path(), "1").await;
    let id = Uuid::new_v4();
    let mailbox = "0".repeat(32);
    for (method, path) in [
        ("GET", "/v1/info".to_owned()),
        ("GET", "/v1/devices".to_owned()),
        ("POST", "/v1/devices".to_owned()),
        ("POST", format!("/v1/devices/{id}/revoke")),
        ("POST", format!("/v1/pairing/{mailbox}")),
        ("DELETE", format!("/v1/pairing/{mailbox}")),
        ("GET", "/v1/sync/pull?cursor=0".to_owned()),
        ("POST", "/v1/sync/push".to_owned()),
        ("GET", "/v1/sync/events?cursor=0".to_owned()),
        ("GET", "/v1/relay".to_owned()),
        ("GET", "/v1/sessions".to_owned()),
        ("POST", "/v1/sessions".to_owned()),
        ("GET", format!("/v1/sessions/{id}")),
        ("DELETE", format!("/v1/sessions/{id}")),
    ] {
        for token in [None, Some("invalid")] {
            let method = method.parse().unwrap();
            let mut request = server.http.request(method, format!("{}{path}", server.url));
            if let Some(token) = token {
                request = request.bearer_auth(token);
            }
            let response = request.send().await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
        }
    }
    for path in ["/healthz", "/readyz"] {
        let response = reqwest::get(format!("{}{path}", server.url)).await.unwrap();
        assert_eq!(response.text().await.unwrap(), "ok");
    }
    // Strangers cannot use the server as a message drop.
    let response = server
        .post(&format!("/v1/pairing/{mailbox}/guest"), &"hi")
        .await;
    assert_eq!(code(response).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn sign_in_is_bound_and_single_use() {
    let dir = tempfile::tempdir().unwrap();
    let server = Fixture::new(dir.path(), "1").await;
    let (a, b) = (Keys::new(1), Keys::new(2));
    assert!(server.bootstrap(&a).await.status().is_success());
    assert!(server.app.store.setup_token().is_none());
    assert_eq!(
        code(server.bootstrap(&b).await).await,
        ErrorCode::AuthenticationFailed
    );

    let challenge = server.challenge(&a).await;
    let wrong_server = server.answer(&a, "other.example.com", challenge).await;
    assert_eq!(wrong_server.status(), StatusCode::UNAUTHORIZED);
    // A failed answer spends the challenge, and so does a good one.
    let late = server.answer(&a, &server.audience, challenge).await;
    assert_eq!(late.status(), StatusCode::UNAUTHORIZED);
    let challenge = server.challenge(&a).await;
    let good = server.answer(&a, &server.audience, challenge).await;
    assert!(good.status().is_success());
    let replay = server.answer(&a, &server.audience, challenge).await;
    assert_eq!(replay.status(), StatusCode::UNAUTHORIZED);

    // Unknown devices get a challenge too, but never a token.
    let challenge = server.challenge(&b).await;
    let unknown = server.answer(&b, &server.audience, challenge).await;
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);

    // Revocation drops the tokens, for good.
    let token = server.sign_in(&a).await;
    server.app.store.add_device(&b.device).await.unwrap();
    server.app.revoke(a.device.id).await.unwrap();
    let response = server.push(&token, vec![]).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let error = server.app.store.add_device(&a.device).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::AlreadyExists);
}

#[tokio::test]
async fn the_log_is_checked_compacted_and_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let server = Fixture::new(dir.path(), "1").await;
    let (a, stranger) = (Keys::new(1), Keys::new(2));
    server.bootstrap(&a).await;
    let token = server.sign_in(&a).await;

    let first = a.envelope(1, 1, 100);
    let mut forged = first.clone();
    forged.sealed[0] ^= 1;
    // One bad change refuses the whole batch.
    let batch = vec![first.clone(), forged];
    assert_eq!(
        code(server.push(&token, batch).await).await,
        ErrorCode::InvalidInput
    );
    let foreign = vec![first.clone(), stranger.envelope(2, 1, 100)];
    assert_eq!(
        code(server.push(&token, foreign).await).await,
        ErrorCode::InvalidInput
    );
    assert_eq!(server.pull(&token, 0).await.head, 0);

    // Repeating is harmless, and a newer version replaces the older one.
    for _ in 0..2 {
        let response = server.push(&token, vec![first.clone()]).await;
        assert!(response.status().is_success());
    }
    assert_eq!(
        server.pull(&token, 0).await.envelopes.as_slice(),
        std::slice::from_ref(&first)
    );
    let second = a.envelope(1, 2, 100);
    server.push(&token, vec![second.clone()]).await;
    server.push(&token, vec![first]).await;
    let page = server.pull(&token, 0).await;
    assert_eq!(page.envelopes, [second]);
    assert_eq!(page.next, page.head);
    assert!(server.pull(&token, page.head).await.envelopes.is_empty());

    // Quota, batch size and body size.
    let large = |sequence| a.envelope(u128::from(sequence), sequence, 400 * 1024);
    let response = server
        .push(&token, vec![large(3), large(4), large(5)])
        .await;
    assert_eq!(code(response).await, ErrorCode::LimitExceeded);
    assert_eq!(server.pull(&token, 0).await.envelopes.len(), 1);
    // Replacing content frees its space.
    for sequence in 6..16 {
        let envelope = a.envelope(1, sequence, 400 * 1024);
        let response = server.push(&token, vec![envelope]).await;
        assert!(response.status().is_success(), "{sequence}");
    }
    let many = (100..=100 + limits::BATCH as u64).map(|s| a.envelope(9, s, 10));
    let response = server.push(&token, many.collect()).await;
    assert_eq!(code(response).await, ErrorCode::LimitExceeded);
    let response = server
        .http
        .post(format!("{}/v1/sync/push", server.url))
        .bearer_auth(&token)
        .body(vec![0; limits::BODY + 4096])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn optional_features_are_off_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let server = Fixture::new(dir.path(), "1").await;
    let a = Keys::new(1);
    server.bootstrap(&a).await;
    let token = server.sign_in(&a).await;
    let response = server
        .http
        .get(format!("{}/v1/sessions", server.url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(code(response).await, ErrorCode::Unsupported);
    let response = server
        .http
        .get(format!("{}/v1/relay", server.url))
        .bearer_auth(&token)
        .header("connection", "Upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
        .send()
        .await
        .unwrap();
    assert_eq!(code(response).await, ErrorCode::Unsupported);
}

#[tokio::test]
async fn guessing_is_slowed_down() {
    let dir = tempfile::tempdir().unwrap();
    let server = Fixture::new(dir.path(), "1").await;
    let keys = Keys::new(1);
    let body = ChallengeRequest {
        device_id: keys.device.id,
    };
    let mut limited = false;
    for _ in 0..80 {
        let status = server.post("/v1/auth/challenge", &body).await.status();
        limited |= status == StatusCode::TOO_MANY_REQUESTS;
    }
    assert!(limited);
}

#[tokio::test]
async fn slow_clients_only_use_their_own_slots() {
    use tokio::io::AsyncWriteExt;

    let dir = tempfile::tempdir().unwrap();
    let server = Fixture::with_proxy(dir.path(), "1", true).await;
    let address = server.url.trim_start_matches("http://").to_owned();
    let mut held = Vec::new();
    for _ in 0..40 {
        let mut stream = tokio::net::TcpStream::connect(&address).await.unwrap();
        let head = "POST /v1/bootstrap HTTP/1.1\r\nHost: x\r\n\
                    X-Forwarded-For: 198.51.100.7\r\nContent-Type: application/json\r\n\
                    Content-Length: 1000\r\n\r\n{";
        stream.write_all(head.as_bytes()).await.unwrap();
        held.push(stream);
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let from = |ip: &str| {
        server
            .http
            .get(format!("{}/healthz", server.url))
            .header("x-forwarded-for", ip)
            .send()
    };
    let response = from("198.51.100.7").await.unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    let response = from("198.51.100.8").await.unwrap();
    assert_eq!(response.text().await.unwrap(), "ok");
    drop(held);
}
