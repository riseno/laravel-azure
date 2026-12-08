//! What the calls put in spans and logs, at every level: never a token, the client secret, a SAS
//! token's signature, a storage key or its Shared Key signature, or a secret's value. Alone in its
//! test binary, with one test, since `tracing` caches which callsites are on across threads.

mod common;

use std::fmt;
use std::sync::{Arc, Mutex};

use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

use common::{CLIENT_SECRET, TENANT, access_token, configure, token, token_endpoint};

/// Azurite's key, which the SDK must not log.
const AZURITE_KEY: &str =
    "Eby8vdM02xNOcqFlqUwJPLlmEtlCDXJ1OUzFT50uSRZ6IFsuFq2UVErCz4I6tq/K1SZFPTOtr/KBHBeksoGMGw==";

/// Every span and event, as `span|event target name field=value ...` lines, at every level.
#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<String>>>);

impl Captured {
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    fn push(&self, line: String) {
        self.0.lock().unwrap().push(line);
    }
}

struct Fields(String);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.0.push_str(&format!(" {}={value:?}", field.name()));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.0.push_str(&format!(" {}={value}", field.name()));
    }
}

impl<S: Subscriber> Layer<S> for Captured {
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: Context<'_, S>) {
        let metadata = attributes.metadata();
        let mut fields = Fields(format!("span {} {}", metadata.target(), metadata.name()));
        attributes.record(&mut fields);
        self.push(fields.0);
    }

    fn on_record(&self, _span: &Id, values: &Record<'_>, _context: Context<'_, S>) {
        let mut fields = Fields("record".to_owned());
        values.record(&mut fields);
        self.push(fields.0);
    }

    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        let mut fields = Fields(format!("event {} {}", metadata.target(), metadata.level()));
        event.record(&mut fields);
        self.push(fields.0);
    }
}

#[laravel::test]
async fn no_token_key_signature_or_secret_reaches_a_span_or_a_log_line() {
    let captured = Captured::default();
    let _subscriber =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(captured.clone()));

    // The service principal's token, for Blob Storage, Key Vault and `azure:whoami`.
    let app = configure().create();
    app.scope(async || {
        let _http = client::fake()
            .with(&token_endpoint(), token(&access_token()))
            .with("invoices.blob.core.windows.net/*", client::response().status(201))
            .with(
                "billing.vault.azure.net/*",
                client::sequence()
                    .push(client::response().status(401).header(
                        "www-authenticate",
                        &format!(
                            r#"Bearer authorization="https://login.microsoftonline.com/{TENANT}", resource="https://vault.azure.net""#
                        ),
                    ))
                    .push(json!({"id": "https://billing.vault.azure.net/secrets/db-password/1", "value": "hunter2"})),
            );

        let blob = laravel_azure::blob().await.unwrap();
        blob.blob_container_client("orders").create(None).await.unwrap();
        let secrets = laravel_azure::secrets().await.unwrap();
        secrets.get_secret("db-password", None).await.unwrap();
        app.command("azure:whoami").await.assert_successful();
    })
    .await;

    // A SAS token, on a call that succeeds and on one that no fake answers.
    let app = configure()
        .with_env(
            "AZURE_STORAGE_SAS_TOKEN",
            "sv=2022-11-02&ss=b&sig=test-sas-signature",
        )
        .create();
    app.scope(async || {
        let _http = client::fake()
            .with(
                "invoices.blob.core.windows.net/orders*",
                client::response().status(201),
            )
            .prevent_stray_requests();

        let blob = laravel_azure::blob().await.unwrap();
        blob.blob_container_client("orders")
            .create(None)
            .await
            .unwrap();
        blob.blob_container_client("refunds")
            .create(None)
            .await
            .unwrap_err();
    })
    .await;

    // Azurite's key, which signs each request.
    let app = configure()
        .with_env(
            "AZURE_STORAGE_CONNECTION_STRING",
            "UseDevelopmentStorage=true",
        )
        .create();
    let signature = app
        .scope(async || {
            let http = client::fake().with("127.0.0.1:10000/*", client::response().status(201));

            let blob = laravel_azure::blob().await.unwrap();
            blob.blob_container_client("orders")
                .create(None)
                .await
                .unwrap();

            let authorization = http.sent()[0].header("authorization").unwrap().to_owned();
            authorization.rsplit(':').next().unwrap().to_owned()
        })
        .await;

    let lines = captured.lines();
    let has = |needle: &str| lines.iter().any(|line| line.contains(needle));
    // The calls were traced and logged...
    assert!(
        has(
            "span laravel::http::client http_client method=PUT url=https://invoices.blob.core.windows.net/orders"
        ),
        "{lines:#?}"
    );
    assert!(has("sig=REDACTED"), "{lines:#?}");
    assert!(
        has("no fake matches the request PUT https://invoices.blob.core.windows.net/refunds"),
        "{lines:#?}"
    );
    // ...without a token, the client secret, the SAS signature, the key, its signature, or the
    // secret's value.
    for secret in [
        access_token().as_str(),
        CLIENT_SECRET,
        "test-sas-signature",
        AZURITE_KEY,
        &signature,
        "hunter2",
    ] {
        let leaks: Vec<_> = lines.iter().filter(|line| line.contains(secret)).collect();
        assert!(leaks.is_empty(), "{secret} leaked: {leaks:#?}");
    }
}
