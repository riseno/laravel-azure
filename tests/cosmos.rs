//! The Cosmos DB client, which sends with its own HTTP client and reads the account as it's built.
//! A server on this machine stands in for the emulator, and answers nothing the client accepts.

mod common;

use common::{configure, serve_once};

/// The Cosmos DB emulator's key, which Microsoft publishes for it.
const EMULATOR_KEY: &str =
    "C2y6yDjf5/R+ob0N8A7Cgv30VRDJIWEHLM+4QDU5DE2nQ9nDuVTqobD4b8mGGyPMbIZnqyMsEcaGQy67XIw/Jw==";

#[laravel::test]
async fn the_client_reads_the_account_of_the_connection_string_as_its_built() {
    let (url, server) = serve_once(503, "", "");
    let app = configure()
        .with_env(
            "AZURE_COSMOS_CONNECTION_STRING",
            format!("AccountEndpoint={url}/;AccountKey={EMULATOR_KEY}"),
        )
        .create();

    let error = app
        .scope(async || laravel_azure::cosmos().await.err().unwrap())
        .await;

    // The client's first request is its HTTP/2 connectivity probe, and the account's properties
    // come next, from the server that closed.
    server.join().unwrap();
    let error = format!("{error:#}");
    assert!(
        error.contains(&format!("AccountProperties fetch from {url}/")),
        "{error}"
    );
    assert!(!error.contains(EMULATOR_KEY), "{error}");
}
