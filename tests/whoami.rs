//! `azure:whoami` in an application, with Entra ID answered by Laravel's HTTP fake.

mod common;

use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

use common::{
    CLIENT, OBJECT, TENANT, access_token, app, asks_for_a_token, jwt, token, token_endpoint,
};

#[laravel::test(app = app)]
async fn whoami_prints_the_tenant_and_the_service_principal(app: Application) {
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .prevent_stray_requests();

    app.command("azure:whoami")
        .await
        .assert_successful()
        .assert_output_contains(&format!("Tenant: {TENANT}"))
        .assert_output_contains(&format!("Principal: application {CLIENT}"))
        .assert_output_contains(&format!("Object ID: {OBJECT}"))
        .assert_output_contains("Credential: ClientSecretCredential");
    http.assert_sent_count(1)
        .assert_sent(|request| asks_for_a_token(request, "https://management.azure.com/.default"));
}

#[laravel::test(app = app)]
async fn whoami_names_a_user_by_their_sign_in_name(app: Application) {
    let user = jwt(json!({
        "tid": TENANT,
        "oid": OBJECT,
        "upn": "alice@contoso.com",
        "idtyp": "user",
    }));
    let _http = client::fake().with(&token_endpoint(), token(&user));

    app.command("azure:whoami")
        .await
        .assert_successful()
        .assert_output_contains("Principal: alice@contoso.com");
}

#[laravel::test(app = app)]
async fn whoami_fails_when_entra_id_refuses_the_secret(app: Application) {
    let _http = client::fake().with(
        &token_endpoint(),
        client::response().status(401).json(json!({
            "error": "invalid_client",
            "error_description": "AADSTS7000215: Invalid client secret provided.",
            "error_codes": [7000215],
        })),
    );

    app.command("azure:whoami")
        .await
        .assert_failed()
        .assert_error_output_contains("couldn't be checked")
        .assert_error_output_contains("AADSTS7000215");
}
