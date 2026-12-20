# laravel-azure

[Azure SDK for Rust](https://github.com/Azure/azure-sdk-for-rust) clients in [Laravel Rust](https://laravel.com/rust), built from one set of credentials read from the application's environment.

## Why

- Every client shares one set of credentials, found the way Microsoft's own tools find them: a service principal, a workload identity, managed identity or `az login`.
- Requests go through Laravel's HTTP client, so they show up in Laravel's tracing, and `client::fake()` answers them in tests.
- It's the Azure counterpart of [laravel-aws](https://github.com/riseno/laravel-aws) and [laravel-gcp](https://github.com/riseno/laravel-gcp).

## Requirements

- Rust 1.99 or newer.
- `laravel-rust` 0.4.0. For `laravel-rust` 0.3, use laravel-azure 0.3; for 0.2, use 0.1.

## Install

Turn on a feature for each [service](#services) you call:

```toml
laravel-azure = { version = "0.4", features = ["blob", "secrets"] }
```

Then register the provider in `src/app.rs`:

```rust
.with_providers(|providers| {
    providers.add(laravel_azure::AzureServiceProvider);
})
```

## At a glance

```rust
// Get a service's client from anywhere in the application, one Cargo feature each
let blob = laravel_azure::blob().await?;                   // "blob": BlobServiceClient
let queue = laravel_azure::queue().await?;                 // "queue": QueueServiceClient
let secrets = laravel_azure::secrets().await?;             // "secrets": SecretClient
let keys = laravel_azure::keys().await?;                   // "keys": KeyClient
let cosmos = laravel_azure::cosmos().await?;               // "cosmos": CosmosClient
let producer = laravel_azure::eventhubs_producer().await?; // "eventhubs": ProducerClient

// Or ask the injected service, in a handler, command or job
async fn archive(azure: Inject<Azure>) -> laravel::Result<()> { azure.blob().await?; Ok(()) }

// Call the SDK's own API. Its crate is re-exported under the feature's name
blob.blob_client("orders", "2026/42.pdf").upload(RequestContent::from(pdf), None).await?;
use laravel_azure::blob::models::BlobClientDownloadOptions;

// Any other azure_* client, built once from the shared credentials and HTTP client
let certificates = laravel_azure::client(async |azure| {
    CertificateClient::new(vault, azure.credential(), Some(options))
}).await?;

// A token for a call of your own, and a check of whose it is: `cargo run -- azure:whoami`
let token = azure.credential().get_token(&["https://management.azure.com/.default"], None).await?;

// In tests, Laravel's HTTP fake answers Entra ID and the service
let _http = client::fake().with("https://login.microsoftonline.com/*", fake_token).with("billing.vault.azure.net/*", fake_secret);
```

## Contents

- [Configuration](#configuration)
- [Credentials](#credentials)
- [Getting a client](#getting-a-client)
- [Services](#services)
- [A client of your own](#a-client-of-your-own)
- [Local emulators](#local-emulators)
- [Choosing the HTTP client](#choosing-the-http-client)
- [Tracing and secrets](#tracing-and-secrets)
- [Testing](#testing)
- [Trying it against Azure](#trying-it-against-azure)
- [Limits](#limits)
- [Not supported yet](#not-supported-yet)

The [API reference](docs/api.md) lists every public item, variable, feature and error.

## Configuration

Point the clients at your accounts in `.env`, with the variables Microsoft's own tools read:

```ini
AZURE_STORAGE_ACCOUNT=invoices
AZURE_KEYVAULT_URL=https://billing.vault.azure.net/
```

[docs/api.md](docs/api.md#configuration) lists every variable, with its default and its `AzureConfig` field. `AzureConfig` is an ordinary [configuration section](https://laravel.com/rust/docs/configuration), so `with_config` can change any of it:

```rust
.with_config(|config, _env| {
    config.section_mut::<laravel_azure::AzureConfig>().keyvault_url = Some("https://billing.vault.azure.net/".into());
})
```

The credentials are built the first time a client is asked for, so an application that never calls Azure never looks for them. A client whose variables aren't set fails when it's asked for, and the error names the variables it needs. `AzureConfig`'s `Debug` output leaves out the secrets, the keys, the SAS token and the connection strings.

## Credentials

The clients sign in with the first credential of Azure Identity's default chain whose variables are set:

| # | Credential | Variables |
| --- | --- | --- |
| 1 | A service principal's secret | `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` |
| 2 | A service principal's certificate, with the `certificate` feature, which compiles OpenSSL | `AZURE_CLIENT_CERTIFICATE_PATH` instead of the secret, a PKCS #12 file |
| 3 | A workload identity, as on AKS | `AZURE_FEDERATED_TOKEN_FILE` instead of either |
| 4 | Managed identity, as on App Service, Functions and Container Apps | `IDENTITY_ENDPOINT` or `MSI_ENDPOINT`, which the platform sets; `AZURE_CLIENT_ID` for a user-assigned one |
| 5 | The Azure CLI's login (`az login`), or else the Azure Developer CLI's (`azd auth login`) | none |

A virtual machine's managed identity, on a VM, a scale set or an AKS node, has no variable of its own, so set `AZURE_TOKEN_CREDENTIALS=prod`: it keeps 1 to 3 and ends with managed identity instead of the developer tools. `dev` keeps only the developer tools, and a credential's name, such as `ManagedIdentityCredential`, picks that one.

To check which credentials the application ends up with, run:

```sh
cargo run -- azure:whoami
```

```text
Tenant: 00000000-0000-4000-8000-0000000000a1
Principal: alice@contoso.com
Object ID: 9e8d7c6b-0000-4000-8000-0000000000b1
Credential: DeveloperToolsCredential
```

It prints the claims of a token for Azure Resource Manager, which any principal can get, and the token goes nowhere else. An application's principal prints as `Principal: application <client ID>`.

The credentials cache their tokens and refresh them before they expire, for every client together. For a call of your own, take a token from `azure.credential()`:

```rust
let token = azure.credential().get_token(&["https://management.azure.com/.default"], None).await?;
let subscriptions = laravel::http::client::get("https://management.azure.com/subscriptions?api-version=2022-12-01")
    .token(token.token.secret())
    .await?;
```

## Getting a client

Ask `laravel_azure` for a service's client, from anywhere in the application:

```rust
use laravel_azure::azure_core::http::RequestContent;

let blob = laravel_azure::blob().await?;
blob.blob_client("orders", "2026/42.pdf").upload(RequestContent::from(pdf), None).await?;
```

Or take the `Azure` service as an argument of a handler, a command or a job:

```rust
use laravel::container::Inject;
use laravel_azure::Azure;

async fn archive(azure: Inject<Azure>) -> laravel::Result<()> {
    azure.blob().await?.blob_container_client("orders").create(None).await?;

    Ok(())
}
```

Each client is built once, the first time it's asked for, and later calls return the same `Arc`. A client that fails to build, such as one without its account's variables, is built again on the next call. The clients share their connections and the cached tokens.

Each service's SDK crate is re-exported under its feature's name, so its types need no dependency of your own. `laravel_azure::azure_core` and `laravel_azure::azure_identity` are the SDK's core and identity crates:

```rust
use laravel_azure::blob::models::BlobClientDownloadOptions;
use laravel_azure::queue::models::QueueMessage;
```

## Services

Each feature packages one Azure service, and compiles one SDK crate, so turn on only the ones you call:

| Feature | Service | Client | Variables it needs |
| --- | --- | --- | --- |
| `blob` | Blob Storage | `blob()`: `BlobServiceClient` | `AZURE_STORAGE_ACCOUNT` or `AZURE_STORAGE_CONNECTION_STRING` |
| `queue` | Queue Storage | `queue()`: `QueueServiceClient` | `AZURE_STORAGE_ACCOUNT` or `AZURE_STORAGE_CONNECTION_STRING` |
| `secrets` | Key Vault secrets | `secrets()`: `SecretClient` | `AZURE_KEYVAULT_URL` |
| `keys` | Key Vault keys | `keys()`: `KeyClient` | `AZURE_KEYVAULT_URL` |
| `cosmos` | Cosmos DB | `cosmos()`: `CosmosClient` | `AZURE_COSMOS_ENDPOINT` or `AZURE_COSMOS_CONNECTION_STRING` |
| `eventhubs` | Event Hubs, experimental | `eventhubs_producer()`: `ProducerClient`, `eventhubs_consumer()`: `ConsumerClient` of the `$Default` group | `AZURE_EVENTHUBS_NAMESPACE`, `AZURE_EVENTHUBS_NAME` |

`eventhubs` is experimental because `azure_messaging_eventhubs` is still 0.x: this crate pins 0.15, the last one on the stable `azure_core` 1.x. [docs/api.md](docs/api.md#features) has each feature's crate and what it compiles.

Cosmos DB's control-plane methods, such as `create_database`, need its `control_plane` feature. Turn it on in a dependency of your own, and it's on in `laravel_azure::cosmos` too. Ask for version `1`, not `1.1`: this crate stays on `azure_data_cosmos` 1.0 for now, so 1.1's `read_many`, cross-partition `GROUP BY` and `c2.` checkpoints are gone, and [docs/api.md](docs/api.md#features) says why.

```toml
azure_data_cosmos = { version = "1", default-features = false, features = ["control_plane"] }
```

## A client of your own

Build a client of a service this crate doesn't package, or with settings of your own, from the shared credentials and HTTP client. Add its SDK crate without its default features:

```toml
azure_security_keyvault_certificates = { version = "1", default-features = false }
```

Then pass an async closure that builds the client from `azure.credential()` and `azure.client_options()` to `laravel_azure::client`, or to `azure.client`:

```rust
use azure_security_keyvault_certificates::{CertificateClient, CertificateClientOptions};

let certificates = laravel_azure::client(async |azure| {
    CertificateClient::new(
        "https://billing.vault.azure.net/",
        azure.credential(),
        Some(CertificateClientOptions { client_options: azure.client_options(), ..Default::default() }),
    )
})
.await?;
```

`client_options()` carries the HTTP client, so the new client's requests go through Laravel's too. A second vault, with `azure.client`:

```rust
use laravel_azure::secrets::{SecretClient, SecretClientOptions};

let audit = azure
    .client(async |azure| {
        SecretClient::new(
            "https://audit.vault.azure.net/",
            azure.credential(),
            Some(SecretClientOptions { client_options: azure.client_options(), ..Default::default() }),
        )
    })
    .await?;
```

`client` keeps one client of each type, whichever is built first, in the same place as the packaged methods, so `azure.secrets()` would return the audit vault, or this would return `secrets()`'s. Build a client this way where the application doesn't also call that type's method, such as for a packaged service with settings of your own, in one function the application calls instead. For two clients of one type, build the second with `SecretClient::new` alone, and keep it yourself.

## Local emulators

Point the clients at Microsoft's emulators with their well-known connection strings, in `.env`.

[Azurite](https://learn.microsoft.com/azure/storage/common/storage-use-azurite), for Blob and Queue Storage:

```ini
AZURE_STORAGE_CONNECTION_STRING=UseDevelopmentStorage=true
```

```sh
docker run -d -p 10000:10000 -p 10001:10001 mcr.microsoft.com/azure-storage/azurite \
  azurite --blobHost 0.0.0.0 --queueHost 0.0.0.0 --skipApiVersionCheck
```

- `UseDevelopmentStorage=true` is Azurite's account, `devstoreaccount1`, at `http://127.0.0.1:10000` and `:10001`. `DevelopmentStorageProxyUri=http://azurite` moves it to another host, such as a Compose service.
- This crate signs Azurite's requests with Shared Key and its well-known key, as for any account with `AZURE_STORAGE_KEY`, since the SDK leaves Shared Key to the application.
- Azurite needs `--skipApiVersionCheck`, because the SDK's API version is newer than Azurite's.
- A connection string from the Azure portal works for any account. [docs/api.md](docs/api.md#connection-strings) lists the fields it reads.

The [Cosmos DB emulator](https://learn.microsoft.com/azure/cosmos-db/emulator-linux):

```ini
AZURE_COSMOS_CONNECTION_STRING="AccountEndpoint=http://localhost:8081/;AccountKey=C2y6yDjf5/R+ob0N8A7Cgv30VRDJIWEHLM+4QDU5DE2nQ9nDuVTqobD4b8mGGyPMbIZnqyMsEcaGQy67XIw/Jw=="
```

```sh
docker run -d -p 8081:8081 -p 8080:8080 mcr.microsoft.com/cosmosdb/linux/azure-cosmos-emulator:vnext-latest
```

The SDK allows the emulator's plain HTTP only for `localhost`, `127.0.0.1`, or the host in `AZURE_COSMOS_EMULATOR_HOST`. Over HTTPS, the machine has to trust the emulator's certificate.

## Choosing the HTTP client

Pick which HTTP client sends the Azure SDK's requests: Laravel's, the default, or the SDK's own.

```ini
AZURE_HTTP_CLIENT=sdk
```

Or give the SDK's own to one client only, such as Blob Storage's for large uploads:

```rust
use laravel_azure::azure_core::http::ClientOptions;

let options = ClientOptions { transport: Some(laravel_azure::sdk_http_client()), ..azure.client_options() };
```

| | Laravel's (`laravel`) | The SDK's own (`sdk`) |
| --- | --- | --- |
| `http_client` spans and `client::fake()` | yes | no |
| Streams request bodies | no, reads them into memory first | yes |
| Works outside the application, such as in `tokio::spawn` | no | yes |

Blob and Queue Storage, Key Vault and the credentials' token requests use the HTTP client you pick. Cosmos DB sends with an HTTP/2 client of its own, and Event Hubs speaks AMQP, so neither takes one, though the tokens they fetch with the shared credentials do. Laravel's requests use a client of this crate's own, so the application's `before_sending` hooks never see them. [docs/api.md](docs/api.md#http-clients) has the rest.

## Tracing and secrets

Each request is an `http_client` span of Laravel's HTTP client, inside the span of the request, job or command that made the call. A call that fetches a token first, or that Key Vault challenges, has a span for each request:

```text
archive > http_client   POST https://login.microsoftonline.com/<tenant>/oauth2/v2.0/token
archive > http_client   PUT https://invoices.blob.core.windows.net/orders
```

The tasks the SDK spawns, such as Blob Storage's parallel downloads and Event Hubs' token refreshes, run in the caller's context, as `laravel::task::spawn` does, so their spans are in the caller's too.

No secret this crate sends ends up in a span or a log line: Laravel's spans redact each query value, such as a SAS token's `sig`, and hold no headers, and the SDK's log lines redact the `Authorization` header. `tests/leaks.rs` checks every span and log line, and [docs/api.md](docs/api.md#tracing-and-redaction) has the details, including the SDK's own OpenTelemetry spans. Don't turn on `azure_core`'s `debug` feature: it switches the SDK's redaction off.

## Testing

Fake Entra ID's token and the service's answer with `laravel::http::client::fake()`, by URL, so tests make no calls to Azure. Given this function:

```rust
async fn database_password() -> laravel::Result<String> {
    let secret = laravel_azure::secrets().await?.get_secret("db-password", None).await?.into_model()?;

    Ok(secret.value.unwrap_or_default())
}
```

A test fakes the token, then the vault's challenge and its answer:

```rust
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn reads_the_password(_app: Application) {
    let _http = client::fake()
        .with(
            "https://login.microsoftonline.com/*",
            json!({"token_type": "Bearer", "expires_in": 3599, "access_token": "test-token"}),
        )
        .with(
            "billing.vault.azure.net/secrets/*",
            client::sequence()
                .push(client::response().status(401).header(
                    "www-authenticate",
                    r#"Bearer authorization="https://login.microsoftonline.com/test", resource="https://vault.azure.net""#,
                ))
                .push(json!({"value": "hunter2"})),
        )
        .prevent_stray_requests();

    assert_eq!(database_password().await.unwrap(), "hunter2");
}
```

Key Vault answers a call without a token with a challenge that names the scope, so the fake answers with that first. Set a test service principal and the accounts in `with_envs` in `src/testing.rs`, so the tests never reach your own credentials:

```rust
("AZURE_TENANT_ID", "00000000-0000-4000-8000-000000000000"),
("AZURE_CLIENT_ID", "00000000-0000-4000-8000-000000000001"),
("AZURE_CLIENT_SECRET", "test"),
("AZURE_STORAGE_ACCOUNT", "invoices"),
("AZURE_KEYVAULT_URL", "https://billing.vault.azure.net/"),
```

Make up the tenant ID: with a real one, a test that runs outside the application sends a token request that no fake answers to Entra ID.

This crate's own tests reach no Azure service: the unit tests sit next to their code, and each file in `tests/` says what it checks in its first lines. `tests/emulators.rs` runs against Azurite and the Cosmos DB emulator where `AZURITE_CONNECTION_STRING` and `COSMOS_EMULATOR_CONNECTION_STRING` are set, as in CI, and skips, saying so, where they aren't.

## Trying it against Azure

To try the crate against real Azure services:

1. In an Azure subscription, make a resource group with the resources you call: a storage account, a key vault, a Cosmos DB account, an Event Hubs namespace with an event hub.
2. Make a service principal with `az ad sp create-for-rbac --name laravel-azure-test`, which prints its tenant, client ID and secret.
3. Give it a role on each resource: Storage Blob Data Contributor and Storage Queue Data Contributor, Key Vault Secrets User and Key Vault Crypto User, Cosmos DB Built-in Data Contributor (a data-plane role, given with `az cosmosdb sql role assignment create`), and Azure Event Hubs Data Owner.
4. Put `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` and the accounts' variables in `.env`, and run `cargo run -- azure:whoami` to check the principal.

## Limits

With Laravel's HTTP client, the default. [The SDK's own](#choosing-the-http-client) lifts all four:

- Azure calls work only inside the application: while it handles a request or runs a command, job or scheduled task, and in `Application::scope`. A call in a task started with `tokio::spawn` fails and says so; start it with `laravel::task::spawn` instead.
- A streaming request body, such as a blob uploaded from a file, is read into memory first. Upload large blobs in blocks. Response bodies stream.
- Cosmos DB refreshes the account's regions in tasks of its own, outside the application. With Entra ID, that work can't fetch a token there once the cached one expires, until a call in the application fetches the next.
- An Event Hubs client keeps the context of the call that opened it for its token refreshes.

## Not supported yet

- Service Bus and Table Storage: their only Rust crates are the unofficial 0.21 ones, on `azure_core` 0.21, which takes none of 1.x's credentials or HTTP client.
- The Event Hubs emulator and connection strings, which `azure_messaging_eventhubs` 0.15 can't read. Its newer versions need a beta of `azure_core`.
- Sending Cosmos DB's requests through Laravel's HTTP client, and so `client::fake()` and `http_client` spans for them.
- A certificate in a PEM file: `ClientCertificateCredential` reads PKCS #12 only.
- Sovereign clouds' authorities, such as `AZURE_AUTHORITY_HOST`, and Azure Identity's Visual Studio, VS Code and PowerShell credentials.
- The Cosmos DB emulator over HTTPS with its own, untrusted certificate.

## License

MIT. See [LICENSE](LICENSE).
