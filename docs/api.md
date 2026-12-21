# laravel-azure API reference

Every public item of laravel-azure 0.4, the variables it reads, its features and its errors. The [README](../README.md) shows how to use them, and [docs.rs](https://docs.rs/laravel-azure) has each item's documentation.

- [Provider](#provider)
- [Azure](#azure)
- [Helpers](#helpers)
- [Re-exported crates](#re-exported-crates)
- [Features](#features)
- [Configuration](#configuration)
- [Connection strings](#connection-strings)
- [TokenCredentials](#tokencredentials)
- [AzureHttpClient](#azurehttpclient)
- [The azure:whoami command](#the-azurewhoami-command)
- [Errors](#errors)
- [HTTP clients](#http-clients)
- [The SDK's runtime](#the-sdks-runtime)
- [Tracing and redaction](#tracing-and-redaction)

## Provider

`AzureServiceProvider` reads [`AzureConfig`](#configuration), registers `Azure` as a singleton, and registers the `azure:whoami` command. `Azure` is built the first time it's resolved, so an application that never calls Azure never builds its credentials.

```rust
providers.add(laravel_azure::AzureServiceProvider);
```

## Azure

The application's Azure clients, which share one set of credentials and one HTTP client. Take it as `Inject<Azure>`, or with `laravel::resolve::<Azure>()`.

| Method | Returns | What it does |
| --- | --- | --- |
| `config()` | `&AzureConfig` | The config every client starts from. |
| `credential()` | `Arc<dyn TokenCredential>` | The shared credentials, the first of the default chain whose variables are set. They cache their tokens. |
| `client_options()` | `ClientOptions` | The options every packaged client starts from, with the HTTP client of `AZURE_HTTP_CLIENT`. |
| `client(new)` | `laravel::Result<Arc<C>>` | The client of type `C`, which the async closure `new(&Azure) -> Result<C, E>` builds the first time. Later calls return that client, whatever `new` they pass. A build that fails is tried again on the next call. |
| `blob()` | `laravel::Result<Arc<BlobServiceClient>>` | Blob Storage's client, with `blob`. |
| `queue()` | `laravel::Result<Arc<QueueServiceClient>>` | Queue Storage's client, with `queue`. |
| `secrets()` | `laravel::Result<Arc<SecretClient>>` | Key Vault secrets' client, with `secrets`. |
| `keys()` | `laravel::Result<Arc<KeyClient>>` | Key Vault keys' client, with `keys`. |
| `cosmos()` | `laravel::Result<Arc<CosmosClient>>` | Cosmos DB's client, with `cosmos`. It reads the account's regions as it's built. |
| `eventhubs_producer()` | `laravel::Result<Arc<ProducerClient>>` | Event Hubs' producer, with `eventhubs`. It opens its AMQP connection as it's built. |
| `eventhubs_consumer()` | `laravel::Result<Arc<ConsumerClient>>` | Event Hubs' consumer of the `$Default` consumer group, with `eventhubs`. |

A packaged service's method keeps its client in the same place as `client`, under the client's type, so each returns whichever client of its type was built first. `Azure`'s `Debug` output holds no secret.

## Helpers

Functions at the crate root, for code that has no `Azure` at hand. Each resolves `Azure` from the container and calls its method of the same name, so it fails when `AzureServiceProvider` isn't registered, and panics outside the application, as `laravel::resolve` does.

| Function | Returns |
| --- | --- |
| `client(new)` | `laravel::Result<Arc<C>>`, as `Azure::client` |
| `blob()`, `queue()`, `secrets()`, `keys()`, `cosmos()`, `eventhubs_producer()`, `eventhubs_consumer()` | the client, as `Azure`'s method of that name, each with its feature |
| `sdk_http_client()` | `azure_core::http::Transport`: the Azure SDK's own HTTP client, reqwest with Laravel's TLS provider. Each call returns a client with connections of its own. |

## Re-exported crates

| Path | Crate | Feature |
| --- | --- | --- |
| `laravel_azure::azure_core` | `azure_core` 1.1 | always |
| `laravel_azure::azure_identity` | `azure_identity` 1 | always |
| `laravel_azure::blob` | `azure_storage_blob` 1.1 | `blob` |
| `laravel_azure::queue` | `azure_storage_queue` 1.1 | `queue` |
| `laravel_azure::secrets` | `azure_security_keyvault_secrets` 1 | `secrets` |
| `laravel_azure::keys` | `azure_security_keyvault_keys` 1 | `keys` |
| `laravel_azure::cosmos` | `azure_data_cosmos` 1.0 | `cosmos` | Cosmos DB | `azure_data_cosmos` 1.1.2 with `key_auth` and `reqwest`, the first 1.1 that resolves in a new project: 1.1.0 and 1.1.1 need a yanked macros crate. It has 1.1's `read_many`, cross-partition `GROUP BY` and aggregates, and full-text and hybrid search, and it writes `c2.` change-feed checkpoints, which 1.0 can't read; it still reads and writes `c1.` query checkpoints. |
| `laravel_azure::eventhubs` | `azure_messaging_eventhubs` 0.15 | `eventhubs` |

## Features

None is on by default. Each service's feature compiles its SDK crate and adds its client.

| Feature | What it adds | What it compiles |
| --- | --- | --- |
| `blob` | Blob Storage | `azure_storage_blob`, without its default features |
| `queue` | Queue Storage | `azure_storage_queue`, without its default features |
| `secrets` | Key Vault secrets | `azure_security_keyvault_secrets`, without its default features |
| `keys` | Key Vault keys | `azure_security_keyvault_keys`, without its default features |
| `cosmos` | Cosmos DB | `azure_data_cosmos` 1.0 with `key_auth` and `reqwest`. It plans the queries it can in Rust, and asks the gateway for the rest. 1.1.0 and its macros crate are yanked, and 1.1.1 still needs those macros, so this crate stays on 1.0 until they're released again. 1.1's `read_many`, cross-partition `GROUP BY` and the resuming of `c2.` checkpoints are gone for now, and an app that depends on `azure_data_cosmos = "1.1"` itself must change it to `"1"`. |
| `eventhubs` | Event Hubs, experimental | `azure_messaging_eventhubs` 0.15, the last version on the stable `azure_core` 1.x. Its AMQP transport uses native-tls, which compiles OpenSSL on Linux. |
| `certificate` | A service principal's certificate, `AZURE_CLIENT_CERTIFICATE_PATH` | `azure_identity`'s `client_certificate`, which reads the file with OpenSSL |

The SDK crates come without their default features, which compile aws-lc: they use the `ring` TLS provider that Laravel installs when the application starts. Cosmos DB's control-plane methods, such as `create_database`, need `azure_data_cosmos`'s `control_plane` feature, turned on in a dependency of your own. docs.rs builds the six service features, not `certificate`, which adds no API.

## Configuration

`AzureConfig` is a configuration section read from these variables. Every field is public, so `with_config` can set any of them. An unknown value of `AZURE_TOKEN_CREDENTIALS` or `AZURE_HTTP_CLIENT` is reported by the environment's validation, and the field keeps its default.

| Variable | Field | Default | What it sets |
| --- | --- | --- | --- |
| `AZURE_TENANT_ID` | `tenant_id` | none | The tenant of a service principal or a workload identity |
| `AZURE_CLIENT_ID` | `client_id` | none | The client ID of a service principal, a workload identity, or a user-assigned managed identity |
| `AZURE_CLIENT_SECRET` | `client_secret` | none | A service principal's secret |
| `AZURE_CLIENT_CERTIFICATE_PATH` | `client_certificate_path` | none | A service principal's certificate, a PKCS #12 file with its private key, with the `certificate` feature |
| `AZURE_CLIENT_CERTIFICATE_PASSWORD` | `client_certificate_password` | none | The certificate's password |
| `AZURE_FEDERATED_TOKEN_FILE` | `federated_token_file` | none | A workload identity's token file, which AKS sets |
| `IDENTITY_ENDPOINT`, else `MSI_ENDPOINT` | `managed_identity_endpoint` | none | The endpoint App Service, Functions and Container Apps give their managed identity. It only picks managed identity. |
| `AZURE_TOKEN_CREDENTIALS` | `token_credentials` | none | Which credentials the chain may use, a [`TokenCredentials`](#tokencredentials) |
| `AZURE_STORAGE_CONNECTION_STRING` | `storage_connection_string` | none | A storage account's [connection string](#connection-strings). It wins over the next three. |
| `AZURE_STORAGE_ACCOUNT` | `storage_account` | none | The storage account of the Blob and Queue clients |
| `AZURE_STORAGE_KEY` | `storage_key` | none | The account's key, which signs each request with Shared Key instead of the credentials |
| `AZURE_STORAGE_SAS_TOKEN` | `storage_sas_token` | none | A SAS token, which authorizes the requests instead of the credentials or the key |
| `AZURE_KEYVAULT_URL` | `keyvault_url` | none | The vault of the Key Vault clients, such as `https://my-vault.vault.azure.net/` |
| `AZURE_COSMOS_CONNECTION_STRING` | `cosmos_connection_string` | none | A Cosmos DB account's [connection string](#connection-strings), such as the emulator's. It wins over the next two. |
| `AZURE_COSMOS_ENDPOINT` | `cosmos_endpoint` | none | The Cosmos DB account, such as `https://my-account.documents.azure.com:443/` |
| `AZURE_COSMOS_KEY` | `cosmos_key` | none | The account's key, instead of the credentials |
| `AZURE_COSMOS_REGION` | `cosmos_region` | the account's order | The region the Cosmos DB client prefers, with the nearest ones after it, such as `westeurope` |
| `AZURE_EVENTHUBS_NAMESPACE` | `eventhubs_namespace` | none | The Event Hubs namespace, such as `my-namespace.servicebus.windows.net` |
| `AZURE_EVENTHUBS_NAME` | `eventhubs_name` | none | The event hub |
| `AZURE_HTTP_CLIENT` | `http_client` | `laravel` | The HTTP client that sends the requests, an [`AzureHttpClient`](#azurehttpclient) |

`AzureConfig`'s `Debug` output shows `[hidden]` for the client secret, the certificate's password, the storage key, the SAS token and both connection strings.

## Connection strings

The fields are read as Microsoft's tools read them, by name in any letter case.

| Connection string | Fields |
| --- | --- |
| Storage | `UseDevelopmentStorage=true`, Azurite's account, `devstoreaccount1` with its well-known key, at `http://127.0.0.1:10000` and `:10001`, or at `DevelopmentStorageProxyUri`'s host. Otherwise `AccountName`, `AccountKey`, `DefaultEndpointsProtocol` (`https`), `EndpointSuffix` (`core.windows.net`), `BlobEndpoint`, `QueueEndpoint` and `SharedAccessSignature`. |
| Cosmos DB | `AccountEndpoint` and `AccountKey`. Without a key, the shared credentials authorize the requests. |

## TokenCredentials

The values of `AZURE_TOKEN_CREDENTIALS`, in any letter case. Without it, the chain is the README's [credentials](../README.md#credentials) table.

| Value | Variant | The chain |
| --- | --- | --- |
| `dev` | `Dev` | The Azure CLI's login, or else the Azure Developer CLI's |
| `prod` | `Prod` | A service principal or a workload identity, or else managed identity, as on a virtual machine |
| `EnvironmentCredential` | `Environment` | The service principal of `AZURE_CLIENT_SECRET` or `AZURE_CLIENT_CERTIFICATE_PATH` |
| `WorkloadIdentityCredential` | `WorkloadIdentity` | The workload identity of `AZURE_FEDERATED_TOKEN_FILE` |
| `ManagedIdentityCredential` | `ManagedIdentity` | Managed identity, user-assigned with `AZURE_CLIENT_ID` |
| `AzureCliCredential` | `AzureCli` | The Azure CLI's login |
| `AzureDeveloperCliCredential` | `AzureDeveloperCli` | The Azure Developer CLI's login |

A service principal or a workload identity needs both `AZURE_TENANT_ID` and `AZURE_CLIENT_ID`.

## AzureHttpClient

| Value | Variant | What sends the requests |
| --- | --- | --- |
| `laravel`, the default | `Laravel` | Laravel's HTTP client, within the application only |
| `sdk` | `Sdk` | The Azure SDK's own, as `sdk_http_client()` builds it, from anywhere |

## The azure:whoami command

`cargo run -- azure:whoami` fetches a token for Azure Resource Manager, `https://management.azure.com/.default`, which every principal can get, and prints its claims. Only Entra ID can verify a token's signature, so the claims are read as they are, and the token goes nowhere else.

| Line | From |
| --- | --- |
| `Tenant:` | the `tid` claim |
| `Principal:` | `upn`, `unique_name` or `preferred_username` for a user, or `application <appid>` for a service principal, a workload identity or a managed identity |
| `Object ID:` | the `oid` claim |
| `Credential:` | the credential's name in Azure Identity, such as `ClientSecretCredential` |

It exits with `0`, or prints `The Azure credentials couldn't be checked: <error>` and exits with `1`.

## Errors

Every fallible item returns `laravel::Result`, with a `laravel::Error` that says what's missing. The SDK's own errors pass through as they are.

| When | The error says |
| --- | --- |
| A storage client without an account | `the storage clients need AZURE_STORAGE_ACCOUNT or AZURE_STORAGE_CONNECTION_STRING` |
| A storage connection string without an account | `the storage connection string has neither AccountName nor BlobEndpoint` (or `QueueEndpoint`) |
| A storage connection string with a key and no account | `the storage connection string has an AccountKey but no AccountName` |
| A storage endpoint that isn't a URL | ``the storage endpoint `<endpoint>` isn't a URL: <error>`` |
| A Key Vault client without a vault | `the Key Vault clients need AZURE_KEYVAULT_URL` |
| The Cosmos DB client without an account | `the Cosmos DB client needs AZURE_COSMOS_ENDPOINT or AZURE_COSMOS_CONNECTION_STRING` |
| A Cosmos DB connection string without an endpoint | `the Cosmos DB connection string has no AccountEndpoint` |
| A Cosmos DB endpoint that isn't a URL | ``the Cosmos DB endpoint `<endpoint>` isn't a URL: <error>`` |
| The Event Hubs clients without a namespace or an event hub | `the Event Hubs clients need AZURE_EVENTHUBS_NAMESPACE and AZURE_EVENTHUBS_NAME` |
| `AZURE_TOKEN_CREDENTIALS=EnvironmentCredential` without a service principal | `... needs AZURE_TENANT_ID, AZURE_CLIENT_ID, and AZURE_CLIENT_SECRET or AZURE_CLIENT_CERTIFICATE_PATH` |
| `AZURE_TOKEN_CREDENTIALS=WorkloadIdentityCredential` without a workload identity | `... needs AZURE_TENANT_ID, AZURE_CLIENT_ID and AZURE_FEDERATED_TOKEN_FILE` |
| A certificate without the `certificate` feature | ``AZURE_CLIENT_CERTIFICATE_PATH needs laravel-azure's `certificate` feature`` |
| A certificate that can't be read | ``the Azure client certificate `<path>` can't be read: <error>`` |
| A request through Laravel's HTTP client outside the application | `laravel-azure sends Azure requests with Laravel's HTTP client, which works only inside the application: ...` |

No error holds a key: a connection string's error names the field it misses, not the string, and a failed request's error names the URL without its query string.

## HTTP clients

Laravel's HTTP client, the default, sends the requests of Blob and Queue Storage, Key Vault and the credentials' token requests, because `azure_core` takes an HTTP client of the application's in each client's `ClientOptions`. Cosmos DB sends with an HTTP/2 client of its own, which only its internal mocking feature replaces, and Event Hubs speaks AMQP, so neither takes one.

- The requests use a `Client::new()` of this crate's own, not the application's registered `Client`, so the application's `before_sending` hooks never see them: a hook runs after Shared Key has signed the request, and a token it adds for another API would go to Azure.
- The client follows no redirects and never retries, because the Azure SDK does both, and it waits 60 seconds for a response, as the SDK's own client does.
- A streaming request body is read into memory first, since Laravel's client sends bytes or a file. Response bodies stream.
- It works only where Laravel's HTTP client finds the application, in the task's context: while it handles a request or runs a command, job or scheduled task, in `Application::scope`, or in a task spawned with `laravel::task::spawn`.

`AZURE_HTTP_CLIENT=sdk`, or `sdk_http_client()` in one client's options, sends with the Azure SDK's own instead: reqwest with Laravel's TLS provider. Its requests stream their bodies and work from anywhere, but `client::fake()` doesn't answer them, and they have no `http_client` span.

## The SDK's runtime

The SDK spawns tasks of its own, such as Blob Storage's parallel downloads and Event Hubs' token refreshes. The first `Azure` installs a runtime for them that starts each one in the context of the task that spawns it, as `laravel::task::spawn` does, so their requests go through Laravel's HTTP client too. The SDK's runtime is the process's, so an application that installed its own keeps it. Cosmos DB starts its background tasks with `tokio::spawn`, outside the application.

## Tracing and redaction

- Each request through Laravel's HTTP client is an `http_client` span, with the method, the URL and the status, inside the span of the request, job or command that made the call.
- Its spans leave the query string out of `url`, and redact each query value in `url.full` and in its log lines, so a SAS token's `sig` shows as `sig=REDACTED`. They hold no headers.
- The Azure SDK opens no spans of its own unless a client's `instrumentation` options have an OpenTelemetry tracer provider, from `azure_core_opentelemetry`. It logs each request and response at `debug`, with the `Authorization` header and every query value but `api-version` redacted. `azure_core`'s `debug` feature switches that redaction off.
- The credentials' tokens, the client secret and the keys are in no `Debug` output.

`tests/leaks.rs` reads every span and log line, at every level, of calls with a service principal's token, a SAS token, Azurite's key, Key Vault and `azure:whoami`, and checks that no token, client secret, SAS signature, key, Shared Key signature or secret value is in any of them.
