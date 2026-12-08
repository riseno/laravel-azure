//! The spans of a Blob Storage call: an `http_client` span for the token request and one for the
//! call. Alone in its test binary, since `tracing` caches which spans are on across threads, and
//! tests on other threads would switch the spans off.

mod common;

use laravel::http::client;
use tracing::Level;
use tracing_subscriber::layer::SubscriberExt;

use common::{Spans, access_token, app, token, token_endpoint};

#[laravel::test(app = app)]
async fn each_request_of_a_call_is_an_http_client_span_inside_the_callers() {
    let spans = Spans::default();
    let _subscriber =
        tracing::subscriber::set_default(tracing_subscriber::registry().with(spans.clone()));
    let _http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with(
            "invoices.blob.core.windows.net/*",
            client::response().status(201),
        );

    let span = tracing::span!(Level::INFO, "archive");
    let _entered = span.enter();
    let blob = laravel_azure::blob().await.unwrap();
    blob.blob_container_client("orders")
        .create(None)
        .await
        .unwrap();

    assert_eq!(
        spans.paths(),
        ["archive", "archive > http_client", "archive > http_client"]
    );
}
