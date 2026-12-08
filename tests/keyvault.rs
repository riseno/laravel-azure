//! Key Vault calls in an application, answered by Laravel's HTTP fake: the vault's challenge, the
//! service principal's token for the challenge's scope, and the call again with it.

mod common;

use laravel::http::client::{self, FakeResponse};
use serde_json::json;

use common::{TENANT, access_token, app, asks_for_a_token, bearer, token, token_endpoint};

const VAULT: &str = "https://billing.vault.azure.net";

/// The vault's answer to a call without a token, which names the scope to ask Entra ID for.
fn challenge() -> FakeResponse {
    client::response().status(401).header(
        "www-authenticate",
        &format!(
            r#"Bearer authorization="https://login.microsoftonline.com/{TENANT}", resource="https://vault.azure.net""#
        ),
    )
}

#[laravel::test(app = app)]
async fn a_secret_is_read_with_a_token_for_the_vaults_challenge() {
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with(
            &format!("{VAULT}/secrets/*"),
            client::sequence().push(challenge()).push(json!({
                "id": format!("{VAULT}/secrets/db-password/4387e9f3d6e14c459867679a90fd0f79"),
                "value": "hunter2",
            })),
        )
        .prevent_stray_requests();

    let secrets = laravel_azure::secrets().await.unwrap();
    let secret = secrets
        .get_secret("db-password", None)
        .await
        .unwrap()
        .into_model()
        .unwrap();

    assert_eq!(secret.value.as_deref(), Some("hunter2"));
    http.assert_sent_count(3)
        .assert_sent(|request| asks_for_a_token(request, "https://vault.azure.net/.default"))
        .assert_sent(|request| {
            request
                .url()
                .starts_with(&format!("{VAULT}/secrets/db-password/?api-version="))
                && bearer(request)
        });
}

#[laravel::test(app = app)]
async fn a_key_is_read_from_the_same_vault() {
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with(
            &format!("{VAULT}/keys/*"),
            client::sequence().push(challenge()).push(json!({
                "key": {
                    "kid": format!("{VAULT}/keys/sessions/78deebed173b48e48f55abf87ed4cf71"),
                    "kty": "RSA",
                    "key_ops": ["encrypt", "decrypt"],
                    "n": "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw",
                    "e": "AQAB",
                },
            })),
        )
        .prevent_stray_requests();

    let keys = laravel_azure::keys().await.unwrap();
    let key = keys
        .get_key("sessions", None)
        .await
        .unwrap()
        .into_model()
        .unwrap();

    assert!(
        key.key
            .unwrap()
            .kid
            .unwrap()
            .ends_with("/keys/sessions/78deebed173b48e48f55abf87ed4cf71")
    );
    http.assert_sent(|request| {
        request
            .url()
            .starts_with(&format!("{VAULT}/keys/sessions/?api-version="))
            && bearer(request)
    });
}

#[laravel::test(app = app)]
async fn a_client_of_its_own_shares_the_credentials_and_laravels_http_client() {
    use laravel_azure::secrets::{SecretClient, SecretClientOptions};

    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with(
            "https://audit.vault.azure.net/secrets/*",
            client::sequence()
                .push(challenge())
                .push(json!({"id": "https://audit.vault.azure.net/secrets/signing-key/1", "value": "s3cret"})),
        )
        .prevent_stray_requests();

    // A second vault, which `secrets()` doesn't keep.
    let audit = laravel_azure::client(async |azure| {
        SecretClient::new(
            "https://audit.vault.azure.net/",
            azure.credential(),
            Some(SecretClientOptions {
                client_options: azure.client_options(),
                ..SecretClientOptions::default()
            }),
        )
    })
    .await
    .unwrap();
    audit.get_secret("signing-key", None).await.unwrap();

    http.assert_sent(|request| {
        request
            .url()
            .starts_with("https://audit.vault.azure.net/secrets/signing-key/")
            && bearer(request)
    });
}
