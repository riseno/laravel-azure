//! The credentials of the chain fetching their tokens in an application, answered by Laravel's
//! HTTP fake: a service principal's secret, a workload identity, and a virtual machine's managed
//! identity.

mod common;

use laravel::http::client;
use laravel_azure::Azure;
use serde_json::json;

use common::{CLIENT, access_token, app, asks_for_a_token, configure, token, token_endpoint};

const STORAGE: &str = "https://storage.azure.com/.default";

#[laravel::test(app = app)]
async fn a_service_principals_secret_gets_its_token_from_its_tenant() {
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .prevent_stray_requests();

    let azure = laravel::resolve::<Azure>().await.unwrap();
    let token = azure
        .credential()
        .get_token(&[STORAGE], None)
        .await
        .unwrap();

    assert_eq!(token.token.secret(), access_token());
    http.assert_sent_count(1)
        .assert_sent(|request| asks_for_a_token(request, STORAGE));

    // The token is cached for the next call.
    azure
        .credential()
        .get_token(&[STORAGE], None)
        .await
        .unwrap();
    http.assert_sent_count(1);
}

#[laravel::test]
async fn a_workload_identity_trades_its_token_file_for_a_token() {
    let token_file =
        std::env::temp_dir().join(format!("laravel-azure-federated-{}", std::process::id()));
    std::fs::write(&token_file, "test-federated-token").unwrap();
    let app = configure()
        .with_env("AZURE_CLIENT_SECRET", "")
        .with_env("AZURE_FEDERATED_TOKEN_FILE", token_file.to_str().unwrap())
        .create();

    app.scope(async || {
        let http = client::fake()
            .with(&token_endpoint(), token(&access_token()))
            .prevent_stray_requests();

        let azure = laravel::resolve::<Azure>().await.unwrap();
        azure.credential().get_token(&[STORAGE], None).await.unwrap();

        http.assert_sent(|request| {
            let body = String::from_utf8_lossy(request.body());
            request.url() == token_endpoint()
                && body.contains("client_assertion=test-federated-token")
                && body.contains("client_assertion_type=urn%3Aietf%3Aparams%3Aoauth%3Aclient-assertion-type%3Ajwt-bearer")
                && body.contains(&format!("client_id={CLIENT}"))
        });
    })
    .await;
    std::fs::remove_file(token_file).unwrap();
}

#[laravel::test]
async fn azure_token_credentials_prod_asks_the_virtual_machines_managed_identity() {
    let app = configure()
        .with_env("AZURE_CLIENT_SECRET", "")
        .with_env("AZURE_TOKEN_CREDENTIALS", "prod")
        .create();

    app.scope(async || {
        let http = client::fake()
            .with(
                "169.254.169.254/metadata/identity/oauth2/token*",
                json!({
                    "access_token": access_token(),
                    "expires_on": "4102444800",
                    "resource": "https://storage.azure.com",
                    "token_type": "Bearer",
                }),
            )
            .prevent_stray_requests();

        let azure = laravel::resolve::<Azure>().await.unwrap();
        let token = azure
            .credential()
            .get_token(&[STORAGE], None)
            .await
            .unwrap();

        assert_eq!(token.token.secret(), access_token());
        // `AZURE_CLIENT_ID` names the user-assigned identity.
        http.assert_sent(|request| {
            request.method() == "GET"
                && request
                    .url()
                    .starts_with("http://169.254.169.254/metadata/identity/oauth2/token?")
                && request
                    .url()
                    .contains("resource=https%3A%2F%2Fstorage.azure.com")
                && request.url().contains(&format!("client_id={CLIENT}"))
                && request.header("metadata") == Some("true")
        });
    })
    .await;
}
