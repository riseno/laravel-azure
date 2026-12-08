//! Blob and Queue Storage calls in an application, answered by Laravel's HTTP fake or a server on
//! this machine: Entra ID's token, Azurite's Shared Key, a SAS token, and the SDK's own client.

mod common;

use std::num::NonZero;

use laravel::http::client::{self, Request};
use laravel_azure::Azure;
use laravel_azure::azure_core::http::RequestContent;
use laravel_azure::blob::models::BlobClientDownloadOptions;
use laravel_azure::queue::models::QueueMessage;

use common::{
    access_token, app, asks_for_a_token, bearer, configure, serve_once, token, token_endpoint,
};

const AZURITE: &str = "UseDevelopmentStorage=true";

#[laravel::test(app = app)]
async fn a_blob_call_carries_the_service_principals_token_for_storage() {
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with(
            "invoices.blob.core.windows.net/*",
            client::response().status(201),
        )
        .prevent_stray_requests();

    let blob = laravel_azure::blob().await.unwrap();
    blob.blob_container_client("orders")
        .create(None)
        .await
        .unwrap();

    http.assert_sent_count(2)
        .assert_sent(|request| asks_for_a_token(request, "https://storage.azure.com/.default"))
        .assert_sent(|request| {
            request.method() == "PUT"
                && request.url()
                    == "https://invoices.blob.core.windows.net/orders?restype=container"
                && request.header("x-ms-version").is_some()
                && bearer(request)
        });
}

#[laravel::test]
async fn use_development_storage_signs_azurites_requests_with_its_well_known_key() {
    let app = configure()
        .with_env("AZURE_STORAGE_CONNECTION_STRING", AZURITE)
        .create();

    app.scope(async || {
        let http = client::fake()
            .with("127.0.0.1:10000/*", client::response().status(201))
            .prevent_stray_requests();

        let blob = laravel_azure::blob().await.unwrap();
        blob.blob_container_client("orders")
            .create(None)
            .await
            .unwrap();

        http.assert_sent_count(1).assert_sent(|request| {
            request.url() == "http://127.0.0.1:10000/devstoreaccount1/orders?restype=container"
                && request.header("x-ms-date").is_some()
                && request
                    .header("authorization")
                    .is_some_and(|authorization| {
                        authorization.starts_with("SharedKey devstoreaccount1:")
                    })
        });
    })
    .await;
}

#[laravel::test]
async fn a_sas_token_authorizes_the_calls_without_a_token() {
    let app = configure()
        .with_env(
            "AZURE_STORAGE_SAS_TOKEN",
            "sv=2022-11-02&ss=bq&sig=test-sas-signature",
        )
        .create();

    app.scope(async || {
        let http = client::fake()
            .with(
                "invoices.blob.core.windows.net/*",
                client::response().status(201),
            )
            .prevent_stray_requests();

        let blob = laravel_azure::blob().await.unwrap();
        blob.blob_container_client("orders")
            .create(None)
            .await
            .unwrap();

        http.assert_sent_count(1).assert_sent(|request| {
            request
                .url()
                .starts_with("https://invoices.blob.core.windows.net/orders?")
                && request.url().contains("sig=test-sas-signature")
                && request.url().contains("restype=container")
                && request.header("authorization").is_none()
        });
    })
    .await;
}

/// Blob Storage's answer to a ranged download of `blob`, for the range the request names.
fn ranged(blob: &'static [u8]) -> impl Fn(&Request) -> client::FakeResponse + Send + Sync {
    move |request: &Request| {
        let range = request
            .header("x-ms-range")
            .or(request.header("range"))
            .and_then(|range| range.strip_prefix("bytes="))
            .and_then(|range| range.split_once('-'))
            .map(|(start, end)| {
                (
                    start.parse::<usize>().unwrap(),
                    end.parse::<usize>().unwrap(),
                )
            })
            .unwrap();
        let end = range.1.min(blob.len() - 1);

        client::response()
            .status(206)
            .header(
                "content-range",
                &format!("bytes {}-{end}/{}", range.0, blob.len()),
            )
            .header("etag", "\"0x8DC0FFEE\"")
            .body(&blob[range.0..=end])
    }
}

#[laravel::test(app = app)]
async fn a_parallel_download_sends_each_range_through_laravels_http_client() {
    static BLOB: &[u8] = b"January, February, March, April, May, June, July, August";
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with("invoices.blob.core.windows.net/*", ranged(BLOB))
        .prevent_stray_requests();

    let blob = laravel_azure::blob().await.unwrap();
    let options = BlobClientDownloadOptions {
        partition_size: NonZero::new(8),
        parallel: NonZero::new(4),
        ..BlobClientDownloadOptions::default()
    };
    let download = blob
        .blob_client("reports", "months.txt")
        .download(Some(options))
        .await
        .unwrap();
    let body = download.body.collect().await.unwrap();

    assert_eq!(body.as_ref(), BLOB);
    // The token, then a request for each 8 bytes, most of them from the SDK's own tasks.
    http.assert_sent_count(1 + BLOB.len().div_ceil(8));
}

#[laravel::test(app = app)]
async fn a_queue_message_goes_to_the_queues_messages_with_the_token() {
    let http = client::fake()
        .with(&token_endpoint(), token(&access_token()))
        .with(
            "invoices.queue.core.windows.net/*",
            client::response()
                .status(201)
                .header("content-type", "application/xml")
                .body(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><QueueMessagesList><QueueMessage>\
                     <MessageId>5974b586-0df3-4e2d-ad0c-18e3892bfca2</MessageId>\
                     <InsertionTime>Mon, 07 Dec 2026 10:00:00 GMT</InsertionTime>\
                     <ExpirationTime>Mon, 14 Dec 2026 10:00:00 GMT</ExpirationTime>\
                     <PopReceipt>AgAAAAMAAAAAAAAA</PopReceipt>\
                     <TimeNextVisible>Mon, 07 Dec 2026 10:00:00 GMT</TimeNextVisible>\
                     </QueueMessage></QueueMessagesList>",
                ),
        )
        .prevent_stray_requests();

    let queue = laravel_azure::queue().await.unwrap();
    let message = QueueMessage {
        message_text: Some("shipped".to_owned()),
    };
    let content: RequestContent<_, _> = message.try_into().unwrap();
    let sent = queue
        .queue_client("orders")
        .unwrap()
        .send_message(content, None)
        .await
        .unwrap()
        .into_model()
        .unwrap();

    assert_eq!(
        sent.items.unwrap()[0].message_id.as_deref(),
        Some("5974b586-0df3-4e2d-ad0c-18e3892bfca2")
    );
    http.assert_sent(|request| asks_for_a_token(request, "https://storage.azure.com/.default"))
        .assert_sent(|request| {
            request.method() == "POST"
                && request.url() == "https://invoices.queue.core.windows.net/orders/messages"
                && String::from_utf8_lossy(request.body())
                    .contains("<MessageText>shipped</MessageText>")
                && bearer(request)
        });
}

#[laravel::test]
async fn azure_http_client_sdk_sends_every_call_with_the_sdks_own_client() {
    let (url, server) = serve_once(201, "", "");
    // A server on this machine stands in for Azurite's Blob endpoint.
    let connection_string = format!(
        "AccountName=devstoreaccount1;AccountKey=dGVzdC1rZXk=;\
         BlobEndpoint={url}/devstoreaccount1;QueueEndpoint={url}/devstoreaccount1"
    );
    let app = configure()
        .with_env("AZURE_HTTP_CLIENT", "sdk")
        .with_env("AZURE_STORAGE_CONNECTION_STRING", connection_string)
        .create();

    // Outside the application, where Laravel's HTTP client refuses to send.
    let blob = app.resolve::<Azure>().await.blob().await.unwrap();
    blob.blob_container_client("orders")
        .create(None)
        .await
        .unwrap();

    let request = server.join().unwrap();
    assert!(
        request
            .head
            .starts_with("PUT /devstoreaccount1/orders?restype=container HTTP/1.1\r\n"),
        "{}",
        request.head
    );
    assert!(
        request
            .header("authorization")
            .is_some_and(|authorization| authorization.starts_with("SharedKey devstoreaccount1:")),
        "{}",
        request.head
    );
}

#[laravel::test]
async fn a_call_outside_the_application_fails_instead_of_panicking() {
    let blob = app().resolve::<Azure>().await.blob().await.unwrap();

    let error = blob
        .blob_container_client("orders")
        .create(None)
        .await
        .unwrap_err();

    // The SDK's retry policy wraps the transport's error, which says why.
    let reasons: Vec<_> = std::iter::successors(Some(&error as &dyn std::error::Error), |error| {
        error.source()
    })
    .map(ToString::to_string)
    .collect();
    assert!(
        reasons
            .iter()
            .any(|reason| reason.contains("works only inside the application")),
        "{reasons:?}"
    );
}
