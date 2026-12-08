//! The Event Hubs clients, which speak AMQP and open their connection as they're built. A listener
//! on this machine stands in for the namespace, and closes the connection once it begins.

mod common;

use std::io::Read;
use std::net::TcpListener;
use std::thread::JoinHandle;

use laravel::testing::prelude::*;

use common::configure;

/// An application whose namespace is a listener on this machine, which returns the first bytes it
/// receives.
fn namespace() -> (Application, JoinHandle<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let received = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut start = [0; 2];
        stream.read_exact(&mut start).unwrap();
        start.to_vec()
    });
    let app = configure()
        .with_env("AZURE_EVENTHUBS_NAMESPACE", format!("localhost:{port}"))
        .with_env("AZURE_EVENTHUBS_NAME", "orders")
        .create();

    (app, received)
}

/// The start of a TLS handshake record, as a client's hello begins, of any TLS version.
const TLS_HANDSHAKE: [u8; 2] = [0x16, 0x03];

#[laravel::test]
async fn the_producer_connects_to_the_namespace_over_tls() {
    let (app, received) = namespace();

    let error = app
        .scope(async || laravel_azure::eventhubs_producer().await.err().unwrap())
        .await;

    assert_eq!(received.join().unwrap(), TLS_HANDSHAKE);
    assert!(format!("{error:#}").contains("AMQP"), "{error:#}");
}

#[laravel::test]
async fn the_consumer_connects_to_the_namespace_over_tls() {
    let (app, received) = namespace();

    let error = app
        .scope(async || laravel_azure::eventhubs_consumer().await.err().unwrap())
        .await;

    assert_eq!(received.join().unwrap(), TLS_HANDSHAKE);
    assert!(format!("{error:#}").contains("AMQP"), "{error:#}");
}

#[laravel::test]
async fn without_the_namespace_the_clients_say_which_variables_they_need() {
    let app = configure().create();

    let error = app
        .scope(async || laravel_azure::eventhubs_producer().await.err().unwrap())
        .await;

    assert!(
        error.to_string().contains("AZURE_EVENTHUBS_NAMESPACE"),
        "{error}"
    );
}
