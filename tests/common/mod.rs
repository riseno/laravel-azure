//! An application with the provider and a test service principal, Entra ID's answers for it, and a
//! server on this machine that stands in for an Azure service.

#![allow(dead_code, reason = "each test file uses some of these")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use laravel::foundation::ApplicationBuilder;
use laravel::http::client::{self, FakeResponse, Request};
use laravel::testing::prelude::*;
use laravel_azure::AzureServiceProvider;
use laravel_azure::azure_core::base64;
use serde_json::{Value, json};
use tracing::Subscriber;
use tracing::span::{Attributes, Id};
use tracing_subscriber::layer::{Context, Layer};
use tracing_subscriber::registry::LookupSpan;

pub const TENANT: &str = "00000000-0000-4000-8000-00000000a2e1";
pub const CLIENT: &str = "4a1b2c3d-0000-4000-8000-00000000c11e";
pub const CLIENT_SECRET: &str = "test-client-secret";
pub const OBJECT: &str = "9e8d7c6b-0000-4000-8000-0000000000b1";

/// Entra ID's token endpoint for the test tenant.
pub fn token_endpoint() -> String {
    format!("https://login.microsoftonline.com/{TENANT}/oauth2/v2.0/token")
}

/// An application with the test service principal and a storage account, and without the other
/// credentials, accounts and endpoints of the shell the tests run in. A blank variable is unset.
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("AZURE_CLIENT_CERTIFICATE_PATH", ""),
            ("AZURE_FEDERATED_TOKEN_FILE", ""),
            ("IDENTITY_ENDPOINT", ""),
            ("MSI_ENDPOINT", ""),
            ("AZURE_TOKEN_CREDENTIALS", ""),
            ("AZURE_STORAGE_CONNECTION_STRING", ""),
            ("AZURE_STORAGE_KEY", ""),
            ("AZURE_STORAGE_SAS_TOKEN", ""),
            ("AZURE_COSMOS_CONNECTION_STRING", ""),
            ("AZURE_COSMOS_ENDPOINT", ""),
            ("AZURE_COSMOS_KEY", ""),
            ("AZURE_HTTP_CLIENT", ""),
        ])
        .with_env("AZURE_TENANT_ID", TENANT)
        .with_env("AZURE_CLIENT_ID", CLIENT)
        .with_env("AZURE_CLIENT_SECRET", CLIENT_SECRET)
        .with_env("AZURE_STORAGE_ACCOUNT", "invoices")
        .with_env("AZURE_KEYVAULT_URL", "https://billing.vault.azure.net/")
        .with_providers(|providers| {
            providers.add(AzureServiceProvider);
        })
}

pub fn app() -> Application {
    configure().create()
}

/// An unsigned access token with `claims`, which only Entra ID could verify.
pub fn jwt(claims: Value) -> String {
    format!(
        "{}.{}.test-token-signature",
        base64::encode_url_safe(r#"{"alg":"RS256","typ":"JWT"}"#),
        base64::encode_url_safe(claims.to_string())
    )
}

/// The test service principal's access token.
pub fn access_token() -> String {
    jwt(json!({
        "aud": "https://storage.azure.com",
        "tid": TENANT,
        "oid": OBJECT,
        "appid": CLIENT,
        "idtyp": "app",
    }))
}

/// Entra ID's answer to a token request.
pub fn token(access_token: &str) -> FakeResponse {
    client::response().json(json!({
        "token_type": "Bearer",
        "expires_in": 3599,
        "ext_expires_in": 3599,
        "access_token": access_token,
    }))
}

/// Whether the request asks Entra ID for the test service principal's token for `scope`.
pub fn asks_for_a_token(request: &Request, scope: &str) -> bool {
    let body = String::from_utf8_lossy(request.body());

    request.method() == "POST"
        && request.url() == token_endpoint()
        && body.contains("grant_type=client_credentials")
        && body.contains(&format!("client_id={CLIENT}"))
        && body.contains(&format!("client_secret={CLIENT_SECRET}"))
        && body.contains(&format!(
            "scope={}",
            scope.replace(':', "%3A").replace('/', "%2F")
        ))
}

/// Whether the request carries the test service principal's token.
pub fn bearer(request: &Request) -> bool {
    request.header("authorization") == Some(&format!("Bearer {}", access_token()))
}

/// A request a server on this machine received: its request line, headers and body.
pub struct Received {
    pub head: String,
    pub body: String,
}

impl Received {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }
}

/// A server on this machine that answers one request with `status`, `headers` and `body`, and
/// returns the request.
pub fn serve_once(status: u16, headers: &str, body: &str) -> (String, JoinHandle<Received>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let response = format!(
        "HTTP/1.1 {status} OK\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let (mut head, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().unwrap();
            }
            if line == "\r\n" {
                break;
            }
            head.push_str(&line);
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        reader.into_inner().write_all(response.as_bytes()).unwrap();

        Received {
            head,
            body: String::from_utf8_lossy(&body).into_owned(),
        }
    });

    (url, server)
}

/// Each span that opens, as the path of span names to it, such as `request > http_client`.
#[derive(Clone, Default)]
pub struct Spans(Arc<Mutex<Vec<String>>>);

impl Spans {
    pub fn paths(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, _attributes: &Attributes<'_>, id: &Id, context: Context<'_, S>) {
        let span = context.span(id).expect("the span just opened");
        let path: Vec<_> = span.scope().from_root().map(|span| span.name()).collect();

        self.0.lock().unwrap().push(path.join(" > "));
    }
}
