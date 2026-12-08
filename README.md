# laravel-azure

[Azure SDK for Rust](https://github.com/Azure/azure-sdk-for-rust) clients in [Laravel Rust](https://laravel.com/rust), the Azure counterpart of [laravel-aws](https://github.com/riseno/laravel-aws) and [laravel-gcp](https://github.com/riseno/laravel-gcp). This crate packages the Azure services an application calls most, and gives each one a client built from one shared set of credentials, read from the variables Microsoft's own tools read: `laravel_azure::blob().await?`. The credentials come from a service principal, a workload identity, managed identity or the Azure CLI's login, in Azure Identity's default order, and Blob and Queue Storage also take a storage key, a SAS token or Azurite. By default every HTTP request goes through Laravel's HTTP client, so it shows up in Laravel's tracing and `client::fake()` answers it in tests.

Requires Rust 1.99 or newer and `laravel-rust` 0.2.0. It isn't on crates.io yet, so add it from git, with a feature for each [service](#services) you call:

```toml
laravel-azure = { git = "https://github.com/riseno/laravel-azure", features = ["blob", "secrets"] }
```

Then register the provider in `src/app.rs`:

```rust
.with_providers(|providers| {
    providers.add(laravel_azure::AzureServiceProvider);
})
```

## Configuration

| Variable | Default | What it sets |
| --- | --- | --- |
| `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | *none* | A service principal and its secret |
| `AZURE_CLIENT_CERTIFICATE_PATH`, `AZURE_CLIENT_CERTIFICATE_PASSWORD` | *none* | The service principal's certificate instead, a PKCS #12 file, with the `certificate` feature |
| `AZURE_FEDERATED_TOKEN_FILE` | *none* | A workload identity's token file, which AKS sets |
| `AZURE_TOKEN_CREDENTIALS` | *none* | Which credentials the [chain](#credentials) may use: `dev`, `prod`, or one by its name |
| `AZURE_STORAGE_CONNECTION_STRING` | *none* | A storage account's connection string, such as `UseDevelopmentStorage=true` for [Azurite](#azurite). It wins over the next three |
| `AZURE_STORAGE_ACCOUNT` | *none* | The storage account of the Blob and Queue clients |
| `AZURE_STORAGE_KEY` | *none* | The account's key, which signs each request with Shared Key instead of the credentials |
| `AZURE_STORAGE_SAS_TOKEN` | *none* | A SAS token, which authorizes the requests instead of the credentials |
| `AZURE_KEYVAULT_URL` | *none* | The vault of the Key Vault clients, such as `https://my-vault.vault.azure.net/` |
| `AZURE_COSMOS_CONNECTION_STRING` | *none* | A Cosmos DB account's connection string, such as the [emulator's](#cosmos-db-emulator). It wins over the next two |
| `AZURE_COSMOS_ENDPOINT`, `AZURE_COSMOS_KEY` | *none* | The Cosmos DB account, and its key instead of the credentials |
| `AZURE_COSMOS_REGION` | the account's order | The region the Cosmos DB client prefers, with the nearest ones after it, such as `westeurope` |
| `AZURE_EVENTHUBS_NAMESPACE`, `AZURE_EVENTHUBS_NAME` | *none* | The Event Hubs namespace, such as `my-namespace.servicebus.windows.net`, and the event hub |
| `AZURE_HTTP_CLIENT` | `laravel` | The HTTP client that sends the requests: `laravel` for Laravel's, or `sdk` for [the Azure SDK's own](#the-sdks-http-client) |

`AzureConfig` is an ordinary [configuration section](https://laravel.com/rust/docs/configuration), so `with_config` can change any of it:

```rust
.with_config(|config, _env| {
    config.section_mut::<laravel_azure::AzureConfig>().keyvault_url = Some("https://billing.vault.azure.net/".into());
})
```

The credentials are built the first time a client is asked for, so an application that never calls Azure never looks for them. A client whose variables aren't set fails when it's asked for, saying which variables it needs. `AzureConfig`'s `Debug` output leaves out the secrets, the keys, the SAS token, and the connection strings.

### Credentials

The clients authenticate with the first of these whose variables are set, which is the order of Azure Identity's default chain:

1. A service principal's secret: `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` and `AZURE_CLIENT_SECRET`.
2. A service principal's certificate: `AZURE_CLIENT_CERTIFICATE_PATH` instead of the secret, with the `certificate` feature, which compiles OpenSSL.
3. A workload identity, as on AKS: `AZURE_FEDERATED_TOKEN_FILE` instead of either.
4. Managed identity, where the platform sets `IDENTITY_ENDPOINT` or `MSI_ENDPOINT`, as App Service, Functions and Container Apps do. With `AZURE_CLIENT_ID`, the user-assigned identity of that client ID.
5. The Azure CLI's login, from `az login`, or else the Azure Developer CLI's, from `azd auth login`.

A virtual machine's managed identity, on a VM, a scale set or an AKS node, has no variable to say it's there. Azure Identity's other SDKs find it by asking the metadata endpoint, which the Rust SDK retries for over a minute where there's none, as on a laptop. So `AZURE_TOKEN_CREDENTIALS` says so, as Microsoft's tools read it:

- `prod` keeps 1 to 3, and ends with managed identity instead of the developer tools.
- `dev` keeps only the developer tools.
- A credential's name picks that one: `EnvironmentCredential`, `WorkloadIdentityCredential`, `ManagedIdentityCredential`, `AzureCliCredential` or `AzureDeveloperCliCredential`.

The credentials cache their tokens and refresh them before they expire, for every client together. Their token requests go through the same HTTP client as the clients' own. `azure.credential()` returns them, for a client of your own, or to call an Azure API with Laravel's HTTP client:

```rust
let token = azure.credential().get_token(&["https://management.azure.com/.default"], None).await?;
let subscriptions = laravel::http::client::get("https://management.azure.com/subscriptions?api-version=2022-12-01")
    .token(token.token.secret())
    .await?;
```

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

It fetches a token for Azure Resource Manager, which any principal can get, and prints its claims: the tenant, the user's sign-in name or the application's client ID, and the object ID. The token goes nowhere else. A service principal, a workload identity or a managed identity prints `Principal: application <client ID>`.

## Getting clients

Ask `laravel_azure` for the service's client, from anywhere in the application:

```rust
use laravel_azure::azure_core::http::RequestContent;

let blob = laravel_azure::blob().await?;
blob.blob_client("invoices", "2026/42.pdf").upload(RequestContent::from(pdf), None).await?;
```

Or take the `Azure` service as an argument of a handler, a command or a job, and ask it:

```rust
use laravel::container::Inject;
use laravel_azure::Azure;

async fn database_password(azure: Inject<Azure>) -> laravel::Result<String> {
    let secret = azure.secrets().await?.get_secret("db-password", None).await?.into_model()?;

    Ok(secret.value.unwrap_or_default())
}
```

Each client is built once, the first time it's asked for, and later calls return the same client, in an `Arc`. A client that fails to build, say without its account's variables, is built again on the next call. The clients share the connections and the cached tokens.

The service's SDK crate comes along under the same name, so its types need no dependency of your own:

```rust
use laravel_azure::blob::models::BlobClientDownloadOptions;
use laravel_azure::queue::models::QueueMessage;
```

`laravel_azure::azure_core` and `laravel_azure::azure_identity` are the SDK's core and identity crates, for `ClientOptions`, errors and credentials of your own.

### Services

| Feature | Service | Clients | Transport |
| --- | --- | --- | --- |
| `blob` | Blob Storage | `blob()`: `BlobServiceClient` | Laravel's HTTP client |
| `queue` | Queue Storage | `queue()`: `QueueServiceClient` | Laravel's HTTP client |
| `secrets` | Key Vault secrets | `secrets()`: `SecretClient` | Laravel's HTTP client |
| `keys` | Key Vault keys | `keys()`: `KeyClient` | Laravel's HTTP client |
| `cosmos` | Cosmos DB | `cosmos()`: `CosmosClient` | Cosmos DB's own HTTP/2 client |
| `eventhubs`, experimental | Event Hubs | `eventhubs_producer()`: `ProducerClient` | AMQP over TLS |
| | | `eventhubs_consumer()`: `ConsumerClient`, of the `$Default` consumer group | AMQP over TLS |

Each client is a method of `Azure`, such as `azure.keys()`, and a helper, such as `laravel_azure::keys()`, which one macro generates. Each feature compiles one SDK crate, so turn on only the services you call. The HTTP ones come without their default features, which compile aws-lc: they use the `ring` TLS provider that Laravel installs when the application starts. Blob and Queue Storage, Key Vault and Cosmos DB are 1.x crates. Cosmos DB's bundles Microsoft's prebuilt query plan library, which it loads at runtime, and plans queries with the gateway where it can't.

`eventhubs` is experimental: `azure_messaging_eventhubs` is still 0.x, and this crate pins 0.15, the last one on the stable `azure_core` 1.x. Its AMQP transport uses native-tls, which compiles OpenSSL on Linux. The Event Hubs emulator only takes a connection string's SAS key, which 0.15 doesn't read, so the clients reach a real namespace only, and this crate's tests check their connection, not a sent event.

Cosmos DB's control-plane methods, such as `create_database`, need its `control_plane` feature. Turn it on in your own dependency, and it's in `laravel_azure::cosmos` too:

```toml
azure_data_cosmos = { version = "1.1", default-features = false, features = ["control_plane"] }
```

For a service this crate doesn't package, add its SDK crate, without its default features, and pass an async closure that builds its client from `azure.credential()` and `azure.client_options()` to `laravel_azure::client` or `azure.client`:

```toml
azure_security_keyvault_certificates = { version = "1", default-features = false }
```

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

`client_options()` carries the HTTP client, so the new client's requests go through Laravel's too.

### One service's settings

Build that service's client from its own options, which start from `azure.client_options()`. A second vault, say:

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

`azure.secrets()` returns whichever `SecretClient` was built first, so build it this way in one function that the application calls instead. For two clients of the same type, build the second without `client`, and keep it yourself.

## Azurite

Point the Blob and Queue clients at [Azurite](https://learn.microsoft.com/azure/storage/common/storage-use-azurite) in `.env`, as Microsoft's tools do:

```ini
AZURE_STORAGE_CONNECTION_STRING=UseDevelopmentStorage=true
```

```sh
docker run -d -p 10000:10000 -p 10001:10001 mcr.microsoft.com/azure-storage/azurite \
  azurite --blobHost 0.0.0.0 --queueHost 0.0.0.0 --skipApiVersionCheck
```

`UseDevelopmentStorage=true` is Azurite's well-known account, `devstoreaccount1`, at `http://127.0.0.1:10000/devstoreaccount1` and `:10001` for queues. `DevelopmentStorageProxyUri=http://azurite` moves it to another host, such as a Compose service. The requests are signed with the account's well-known key, with Shared Key, as for any account with `AZURE_STORAGE_KEY`: the SDK leaves Shared Key to the application, and this crate signs each try of each request. Azurite needs `--skipApiVersionCheck` for the SDK's API version, which is newer than Azurite's.

A connection string with `AccountName`, `AccountKey`, `EndpointSuffix`, `BlobEndpoint`, `QueueEndpoint` or `SharedAccessSignature` works for any account, as the Azure portal gives it.

## Cosmos DB emulator

Point the Cosmos DB client at the [emulator](https://learn.microsoft.com/azure/cosmos-db/emulator-linux), with its well-known key:

```ini
AZURE_COSMOS_CONNECTION_STRING="AccountEndpoint=http://localhost:8081/;AccountKey=C2y6yDjf5/R+ob0N8A7Cgv30VRDJIWEHLM+4QDU5DE2nQ9nDuVTqobD4b8mGGyPMbIZnqyMsEcaGQy67XIw/Jw=="
```

```sh
docker run -d -p 8081:8081 -p 8080:8080 mcr.microsoft.com/cosmosdb/linux/azure-cosmos-emulator:vnext-latest
```

The Linux emulator speaks plain HTTP by default, which the SDK allows for `localhost` and `127.0.0.1` only, or the host in `AZURE_COSMOS_EMULATOR_HOST`. Over HTTPS, the emulator's certificate needs to be trusted by the machine, since the SDK's switch for an untrusted one is internal.

## The SDK's HTTP client

Blob and Queue Storage and Key Vault send their requests through Laravel's HTTP client, because `azure_core` takes an HTTP client of the application's: a public `HttpClient` trait, in each client's `ClientOptions`. This is what laravel-aws does with the AWS SDK, and what laravel-gcp found Google's SDK doesn't allow. The credentials' token requests go through it too.

Cosmos DB and Event Hubs don't. Cosmos DB sends with an HTTP/2 client of its own, which only its internal mocking feature replaces, and Event Hubs speaks AMQP. So `client::fake()` doesn't answer their calls, and they have no `http_client` span, though the tokens they fetch with the shared credentials do.

Set `AZURE_HTTP_CLIENT=sdk` to send every request with the Azure SDK's own HTTP client instead, reqwest with Laravel's TLS provider, or give `sdk_http_client()` to one client's options:

```rust
use laravel_azure::azure_core::http::ClientOptions;

let options = ClientOptions { transport: Some(laravel_azure::sdk_http_client()), ..azure.client_options() };
```

Pick it for large uploads: its requests stream their bodies, where Laravel's client reads them into memory first, and they work from anywhere, including in a task started with `tokio::spawn`. What you give up: `client::fake()` doesn't answer them, and they have no `http_client` span.

## Tracing

Each request is an `http_client` span of Laravel's HTTP client, inside the span of the request, job or command that made the call, with the method, the URL and the status. A call that fetches a token first, or that Key Vault challenges, has a span for each request:

```text
archive > http_client   POST https://login.microsoftonline.com/<tenant>/oauth2/v2.0/token
archive > http_client   PUT https://invoices.blob.core.windows.net/orders
```

The SDK runs some work in tasks of its own, such as Blob Storage's parallel downloads and Event Hubs' token refreshes. This crate gives the SDK a runtime that starts them in the caller's context, as `laravel::task::spawn` does, so their requests go through Laravel's HTTP client too, with their spans in the caller's. The SDK's runtime is the process's, so the first `Azure` installs it, unless the application installed its own.

The Azure SDK opens no spans of its own unless a client's `instrumentation` options have an OpenTelemetry tracer provider, from `azure_core_opentelemetry`. It logs each request and response at `debug`, with the headers and query parameters it doesn't know redacted.

### Tokens, keys and SAS tokens

Nothing this crate sends puts a secret in a span or a log line:

- Laravel's HTTP client leaves the query string out of each span's `url`, and redacts each query value in `url.full` and in its log lines, so a SAS token's `sig` shows as `sig=REDACTED`. Its spans hold no headers, so neither a bearer token nor a Shared Key signature.
- The SDK's log lines redact the `Authorization` header and every query value but `api-version`.
- An error from Laravel's HTTP client, such as a request no fake answers, names the URL without its query string.
- The credentials' tokens, the client secret and the keys are in no `Debug` output.

`tests/leaks.rs` reads every span and log line, at every level, of calls with a service principal's token, a SAS token, Azurite's key, Key Vault and `azure:whoami`, and checks that no token, client secret, SAS signature, key, Shared Key signature or secret value is in any of them. Don't turn on `azure_core`'s `debug` feature: it switches the SDK's redaction off.

## Testing

`laravel::http::client::fake()` answers the requests of the HTTP services, and the credentials' token requests, so tests make no calls to Azure. Fake Entra ID's token and the service's answer by URL, as they would send them:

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

Key Vault answers a call without a token with a challenge that names the scope, so fake that first, then the answer. Set a test service principal and the accounts in `with_envs` in `src/testing.rs`, so the tests never reach your own credentials:

```rust
("AZURE_TENANT_ID", "00000000-0000-4000-8000-000000000000"),
("AZURE_CLIENT_ID", "00000000-0000-4000-8000-000000000001"),
("AZURE_CLIENT_SECRET", "test"),
("AZURE_STORAGE_ACCOUNT", "test"),
("AZURE_KEYVAULT_URL", "https://test.vault.azure.net/"),
```

Use a tenant ID of your own making: a real one sends a token request that no fake answers to Entra ID, should a test run outside the application.

This crate's unit tests sit next to the code they test: the variables, the chain's order and `AZURE_TOKEN_CREDENTIALS`, connection strings and Azurite, the Shared Key string to sign, the HTTP client and its redacted errors, the SDK's runtime, the client cache, and a client of each HTTP service. `tests/storage.rs` sends Blob and Queue calls through `client::fake()`, with the service principal's token, Azurite's Shared Key, and a SAS token, downloads a blob in parallel ranges, and sends one with `AZURE_HTTP_CLIENT=sdk` to a server on `127.0.0.1`. `tests/keyvault.rs` reads a secret and a key through the vault's challenge, and a client of a second vault through `laravel_azure::client`. `tests/credentials.rs` fetches the tokens of a service principal, a workload identity and a virtual machine's managed identity, and `tests/certificate.rs` a certificate's. `tests/whoami.rs` runs `azure:whoami` for a service principal and a user, and when Entra ID refuses the secret. `tests/cosmos.rs` and `tests/eventhubs.rs` check that the clients connect to their account and namespace, `tests/tracing.rs` the spans of a call, and `tests/leaks.rs` every span and log line. `tests/emulators.rs` writes and reads a blob and a queue message through Azurite, and an item through the Cosmos DB emulator: CI starts both, and the tests skip, saying so, where `AZURITE_CONNECTION_STRING` or `COSMOS_EMULATOR_CONNECTION_STRING` isn't set or nothing answers. Nothing in them reaches Azure.

## A test against Azure

The tests reach no Azure service. To try the crate against the real thing, you need:

1. An Azure subscription, and a resource group with the resources you call: a storage account, a key vault, a Cosmos DB account, an Event Hubs namespace with an event hub.
2. A service principal, `az ad sp create-for-rbac --name laravel-azure-test`, which prints its tenant, client ID and secret.
3. A role for it on each resource: Storage Blob Data Contributor and Storage Queue Data Contributor, Key Vault Secrets User and Key Vault Crypto User, Cosmos DB Built-in Data Contributor (a data-plane role, given with `az cosmosdb sql role assignment create`), and Azure Event Hubs Data Owner.
4. `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` and the accounts' variables in `.env`, and `cargo run -- azure:whoami` to check the principal.

## What's reused from Laravel Rust

- **Laravel's HTTP client** (`laravel::http::client`), for the HTTP services' and the credentials' requests: its spans, its debug log lines, its redaction, its fakes and its connections. The requests use a `Client::new()` of this crate's own, not the application's registered `Client`, so the application's `before_sending` hooks never see them: a hook runs after Shared Key has signed the request, and a token it adds for another API would go to Azure. The client follows no redirects and never retries, because the Azure SDK does both itself, and it waits 60 seconds for a response, as the SDK's own client does.
- **`laravel::task::spawn`**, for the tasks the SDK spawns.
- **The configuration, container and console**: a derived `Section`, a singleton, and a `#[command]`.

## Limits

With Laravel's HTTP client, the default, which [the SDK's own](#the-sdks-http-client) lifts:

- Azure calls work inside the application, as Laravel's HTTP client does: while it handles a request or runs a command, job or scheduled task, and in `Application::scope`. A call in a task started with `tokio::spawn` fails with an error that says so. Start it with `laravel::task::spawn` instead.
- A streaming request body, such as a blob uploaded from a file, is read into memory before it's sent. Upload large blobs in blocks. Response bodies stream.
- Cosmos DB runs some background work, such as refreshing the account's regions, in tasks of its own, outside the application. With Entra ID, a token that work needs can't be fetched there once the cached one expires, until a call in the application fetches the next.
- An Event Hubs client keeps the context of the call that opened it for its token refreshes.

## Not supported yet

- Service Bus and Table Storage: their only Rust crates, `azure_messaging_servicebus` and `azure_data_tables`, are the unofficial 0.21 ones on `azure_core` 0.21, which takes none of 1.x's credentials or HTTP client.
- The Event Hubs emulator and connection strings, which `azure_messaging_eventhubs` 0.15 can't read, and its newer versions, which need a beta of `azure_core`.
- Sending Cosmos DB's requests through Laravel's HTTP client, and so `client::fake()` and the `http_client` span for them.
- A certificate in a PEM file: `ClientCertificateCredential` reads PKCS #12 only.
- Sovereign clouds' authorities, such as `AZURE_AUTHORITY_HOST`, and Azure Identity's Visual Studio, VS Code and PowerShell credentials.
- The Cosmos DB emulator over HTTPS with its own certificate, untrusted.

## License

MIT. See [LICENSE](LICENSE).
