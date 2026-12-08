//! Blob and Queue Storage against Azurite, and Cosmos DB against its emulator, which CI starts.
//! Each test is skipped, saying why, when its connection string isn't set in the process, or
//! nothing answers at its emulator's address.

mod common;

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use laravel_azure::azure_core::http::RequestContent;
use laravel_azure::cosmos::models::ContainerProperties;
use laravel_azure::queue::models::QueueMessage;
use serde_json::{Value, json};

use common::configure;

/// The connection string in `variable`, when something answers at `address`.
fn emulator(variable: &str, address: &str) -> Option<String> {
    let Ok(connection_string) = std::env::var(variable) else {
        eprintln!("skipped: {variable} isn't set");
        return None;
    };
    let answers = address.to_socket_addrs().is_ok_and(|mut addresses| {
        addresses
            .any(|address| TcpStream::connect_timeout(&address, Duration::from_secs(2)).is_ok())
    });
    if !answers {
        eprintln!("skipped: nothing answers at {address}");
        return None;
    }

    Some(connection_string)
}

/// A name no earlier run used, since an emulator keeps what it's given.
fn unique(name: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();

    format!("{name}-{}-{}", std::process::id(), now.as_micros())
}

#[laravel::test]
async fn blob_storage_writes_and_reads_a_blob_through_azurite() {
    let Some(connection_string) = emulator("AZURITE_CONNECTION_STRING", "127.0.0.1:10000") else {
        return;
    };
    let app = configure()
        .with_env("AZURE_STORAGE_CONNECTION_STRING", connection_string)
        .create();
    let container = unique("invoices");

    app.scope(async || {
        let blob = laravel_azure::blob().await.unwrap();
        let container = blob.blob_container_client(&container);
        container.create(None).await.unwrap();

        let invoice = container.blob_client("2026/42.txt");
        invoice
            .upload(RequestContent::from(b"hello".to_vec()), None)
            .await
            .unwrap();
        let contents = invoice
            .download(None)
            .await
            .unwrap()
            .body
            .collect()
            .await
            .unwrap();

        assert_eq!(contents.as_ref(), b"hello");
    })
    .await;
}

#[laravel::test]
async fn queue_storage_sends_and_receives_a_message_through_azurite() {
    let Some(connection_string) = emulator("AZURITE_CONNECTION_STRING", "127.0.0.1:10001") else {
        return;
    };
    let app = configure()
        .with_env("AZURE_STORAGE_CONNECTION_STRING", connection_string)
        .create();
    let name = unique("orders");

    app.scope(async || {
        let queue = laravel_azure::queue().await.unwrap();
        let orders = queue.queue_client(&name).unwrap();
        orders.create(None).await.unwrap();

        let message = QueueMessage {
            message_text: Some("shipped".to_owned()),
        };
        orders
            .send_message(message.try_into().unwrap(), None)
            .await
            .unwrap();
        let received = orders
            .receive_messages(None)
            .await
            .unwrap()
            .into_model()
            .unwrap();

        let messages = received.items.unwrap();
        assert_eq!(messages[0].message_text.as_deref(), Some("shipped"));
    })
    .await;
}

#[laravel::test]
async fn cosmos_db_writes_and_reads_an_item_through_its_emulator() {
    let Some(connection_string) = emulator("COSMOS_EMULATOR_CONNECTION_STRING", "localhost:8081")
    else {
        return;
    };
    let app = configure()
        .with_env("AZURE_COSMOS_CONNECTION_STRING", connection_string)
        .create();
    let database = unique("shop");

    app.scope(async || {
        let cosmos = laravel_azure::cosmos().await.unwrap();
        cosmos.create_database(&database, None).await.unwrap();
        let database = cosmos.database_client(database.as_str());
        database
            .create_container(ContainerProperties::new("orders", "/id".into()), None)
            .await
            .unwrap();
        let orders = database.container_client("orders", None).await.unwrap();

        orders
            .upsert_item("42", "42", json!({"id": "42", "status": "shipped"}), None)
            .await
            .unwrap();
        let item = orders.read_item("42", "42", None).await.unwrap();
        let item: Value = serde_json::from_slice(&item.into_body().single().unwrap()).unwrap();

        assert_eq!(item["status"], "shipped");
    })
    .await;
}
