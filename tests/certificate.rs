//! A service principal's certificate, `AZURE_CLIENT_CERTIFICATE_PATH`, signing its assertion for a
//! token, answered by Laravel's HTTP fake. The certificate is a throwaway one, for these tests only.

mod common;

use laravel::http::client;
use laravel_azure::Azure;
use laravel_azure::azure_core::base64;
use serde_json::Value;

use common::{CLIENT, access_token, configure, token, token_endpoint};

const CERTIFICATE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/test-only-certificate.pfx"
);

#[laravel::test]
async fn a_certificate_signs_the_assertion_it_trades_for_a_token() {
    let app = configure()
        .with_env("AZURE_CLIENT_SECRET", "")
        .with_env("AZURE_CLIENT_CERTIFICATE_PATH", CERTIFICATE)
        .with_env(
            "AZURE_CLIENT_CERTIFICATE_PASSWORD",
            "test-certificate-password",
        )
        .create();

    app.scope(async || {
        let http = client::fake()
            .with(&token_endpoint(), token(&access_token()))
            .prevent_stray_requests();

        let azure = laravel::resolve::<Azure>().await.unwrap();
        azure
            .credential()
            .get_token(&["https://storage.azure.com/.default"], None)
            .await
            .unwrap();

        let request = &http.sent()[0];
        let body = String::from_utf8_lossy(request.body()).into_owned();
        let assertion = body
            .split('&')
            .find_map(|field| field.strip_prefix("client_assertion="))
            .unwrap();
        let header: Value = serde_json::from_slice(
            &base64::decode_url_safe(assertion.split('.').next().unwrap()).unwrap(),
        )
        .unwrap();

        assert!(body.contains(&format!("client_id={CLIENT}")), "{body}");
        assert_eq!(header["alg"], "RS256");
        // The certificate's SHA-1 thumbprint, which names it to Entra ID.
        assert_eq!(header["x5t"], "Z1kkkQ9iQGsLIQwbMzEvgvdn5JM=");
    })
    .await;
}

#[laravel::test]
async fn a_certificate_that_cant_be_read_fails_the_service_saying_which() {
    let app = configure()
        .with_env("AZURE_CLIENT_SECRET", "")
        .with_env("AZURE_CLIENT_CERTIFICATE_PATH", "/nonexistent/app.pfx")
        .create();

    let error = app
        .scope(async || laravel::resolve::<Azure>().await.err().unwrap())
        .await;

    assert!(
        error
            .to_string()
            .contains("`/nonexistent/app.pfx` can't be read"),
        "{error}"
    );
}
