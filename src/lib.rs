//! Azure SDK for Rust clients in Laravel Rust, configured from the application's environment.
//!
//! [`AzureServiceProvider`] registers [`Azure`], which builds one set of credentials from
//! [`AzureConfig`], as Azure Identity's default chain picks them: a service principal, a workload
//! identity, managed identity, or the Azure CLI's login. Each service this crate packages, behind
//! the Cargo feature of its name, has a helper for each of its clients, such as
//! `laravel_azure::blob().await?`, a method of [`Azure`], such as `azure.blob()`, and its
//! `azure_*` crate under its name, such as `laravel_azure::blob::models`. [`client`] and
//! [`Azure::client`] build a client of any other `azure_*` crate, from [`Azure::credential`] and
//! [`Azure::client_options`]. Each client is built once.
//!
//! The HTTP services' requests go through Laravel's HTTP client, so each one is an `http_client`
//! span, and `laravel::http::client::fake()` answers it in tests. [`AzureHttpClient::Sdk`] and
//! [`sdk_http_client`] send them with the Azure SDK's own instead. Cosmos DB and Event Hubs send
//! with transports of their own, which take no other. `azure:whoami` prints the tenant and the
//! principal the credentials belong to.

mod azure;
mod command;
mod config;
#[cfg(feature = "cosmos")]
mod cosmos_account;
mod credential;
mod http;
mod provider;
mod runtime;
mod services;
#[cfg(any(feature = "blob", feature = "queue"))]
mod shared_key;
#[cfg(any(feature = "blob", feature = "queue"))]
mod storage;

pub use azure::{Azure, client};
/// The `azure_core` crate, for the credentials' and clients' types, such as `ClientOptions`.
pub use azure_core;
/// The `azure_identity` crate, for a credential of your own.
pub use azure_identity;
pub use config::{AzureConfig, AzureHttpClient, TokenCredentials};
pub use http::sdk_http_client;
pub use provider::AzureServiceProvider;
#[allow(
    unused_imports,
    reason = "without a service's feature, there's nothing to export"
)]
pub use services::*;
