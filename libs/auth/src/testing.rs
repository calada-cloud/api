#![allow(clippy::unwrap_used)]

use std::{
    fmt::Debug,
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use aws_lc_rs::{
    encoding::{AsDer, Pkcs8V1Der},
    rsa::{self, KeySize},
};
use axum::{Json, Router, extract::State, http::StatusCode, routing::get, serve::Listener};
use base64::{Engine, prelude::BASE64_STANDARD};
use jsonwebtoken::{Algorithm, EncodingKey, Header, jwk::Jwk};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::aws_lc_rs::default_provider, pki_types::PrivatePkcs8KeyDer},
    server::TlsStream,
};

pub const AUDIENCE: &str = "calada-api";

pub struct SigningKey {
    pub kid: String,
    key: EncodingKey,
}

impl SigningKey {
    pub fn generate(kid: &str) -> Self {
        let pair = rsa::KeyPair::generate(KeySize::Rsa2048).unwrap();
        let der: Pkcs8V1Der<'_> = pair.as_der().unwrap();
        let body = BASE64_STANDARD.encode(der.as_ref());
        let pem = format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n");
        Self {
            kid: kid.to_owned(),
            key: EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap(),
        }
    }

    pub fn sign(&self, claims: &Value) -> String {
        self.sign_with(Algorithm::RS256, claims)
    }

    pub fn sign_with(&self, algorithm: Algorithm, claims: &Value) -> String {
        let mut header = Header::new(algorithm);
        header.kid = Some(self.kid.clone());
        jsonwebtoken::encode(&header, claims, &self.key).unwrap()
    }

    fn public(&self) -> Value {
        let jwk = Jwk::from_encoding_key(&self.key, Algorithm::RS256).unwrap();
        let mut jwk = serde_json::to_value(jwk).unwrap();
        jwk["kid"] = json!(self.kid);
        jwk["use"] = json!("sig");
        jwk
    }
}

#[derive(Clone)]
struct Served {
    issuer: String,
    keys: Arc<Mutex<Vec<Value>>>,
    down: Arc<AtomicBool>,
    fetches: Arc<AtomicUsize>,
}

pub struct FakeIssuer {
    pub key: SigningKey,
    served: Served,
}

struct TlsListener {
    tcp: TcpListener,
    tls: TlsAcceptor,
}

impl Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            let (stream, address) = self.tcp.accept().await.unwrap();
            if let Ok(stream) = self.tls.accept(stream).await {
                return (stream, address);
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}

impl FakeIssuer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        Self::serve(listener, &origin)
    }

    /// In https, with the PEM of the authority that signed its certificate
    pub async fn start_private() -> (Self, String) {
        let mut authority = CertificateParams::default();
        authority.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let authority_key = KeyPair::generate().unwrap();
        let authority_pem = authority.self_signed(&authority_key).unwrap().pem();
        let authority = Issuer::new(authority, authority_key);
        let key = KeyPair::generate().unwrap();
        let certificate = CertificateParams::new(vec!["localhost".into()]).unwrap();
        let certificate = certificate.signed_by(&key, &authority).unwrap();
        let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![certificate.der().clone()],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("https://localhost:{}", tcp.local_addr().unwrap().port());
        let tls = TlsAcceptor::from(Arc::new(config));
        (
            Self::serve(TlsListener { tcp, tls }, &origin),
            authority_pem,
        )
    }

    fn serve<L: Listener<Addr: Debug>>(listener: L, origin: &str) -> Self {
        let key = SigningKey::generate("key-1");
        let served = Served {
            issuer: format!("{origin}/realms/calada"),
            keys: Arc::new(Mutex::new(vec![key.public()])),
            down: Arc::default(),
            fetches: Arc::default(),
        };
        let app = Router::new()
            .route(
                "/realms/calada/.well-known/openid-configuration",
                get(discovery),
            )
            .route("/jwks.json", get(jwks))
            .with_state(served.clone());
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self { key, served }
    }

    pub fn issuer(&self) -> &str {
        &self.served.issuer
    }

    pub fn serve_only(&self, keys: &[&SigningKey]) {
        *self.served.keys.lock().unwrap() = keys.iter().map(|key| key.public()).collect();
    }

    pub fn set_down(&self, down: bool) {
        self.served.down.store(down, Ordering::SeqCst);
    }

    pub fn fetches(&self) -> usize {
        self.served.fetches.load(Ordering::SeqCst)
    }

    pub fn claims(&self, subject: &str) -> Value {
        json!({
            "iss": self.issuer(),
            "sub": subject,
            "aud": ["calada-realm", "account", AUDIENCE],
            "typ": "Bearer",
            "azp": "calada-console",
            "iat": now(),
            "exp": now() + 300,
            "given_name": "Léa",
            "family_name": "Martin",
            "preferred_username": "lea.martin",
        })
    }

    pub fn token(&self, subject: &str) -> String {
        self.key.sign(&self.claims(subject))
    }
}

pub fn now() -> u64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);
    elapsed.unwrap().as_secs()
}

async fn discovery(State(served): State<Served>) -> Result<Json<Value>, StatusCode> {
    served.fetches.fetch_add(1, Ordering::SeqCst);
    if served.down.load(Ordering::SeqCst) {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let origin = served.issuer.trim_end_matches("/realms/calada");
    Ok(Json(json!({
        "issuer": served.issuer,
        "jwks_uri": format!("{origin}/jwks.json"),
    })))
}

async fn jwks(State(served): State<Served>) -> Json<Value> {
    Json(json!({ "keys": *served.keys.lock().unwrap() }))
}
