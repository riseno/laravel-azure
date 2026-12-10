//! The services this crate packages. Each one, behind the Cargo feature of its name, is a
//! re-export of its `azure_*` crate, such as `laravel_azure::blob::models`, and a method of
//! [`Azure`] and a helper for each of its clients, such as `azure.blob()` and
//! `laravel_azure::blob().await?`.

#[cfg(feature = "cosmos")]
mod cosmos_account;
#[cfg(any(feature = "blob", feature = "queue"))]
mod shared_key;
#[cfg(any(feature = "blob", feature = "queue"))]
mod storage;

#[allow(
    unused_imports,
    reason = "without a service's feature, no client needs them"
)]
use std::sync::Arc;

#[allow(
    unused_imports,
    reason = "without a service's feature, no client needs them"
)]
use crate::Azure;

/// The `azure_data_cosmos` crate, for Cosmos DB's clients, `models` and the rest.
#[cfg(feature = "cosmos")]
pub use azure_data_cosmos as cosmos;
/// The `azure_messaging_eventhubs` crate, for Event Hubs' clients, `models` and the rest.
/// Experimental, as the crate is still 0.x.
#[cfg(feature = "eventhubs")]
pub use azure_messaging_eventhubs as eventhubs;
/// The `azure_security_keyvault_keys` crate, for Key Vault keys' `KeyClient`, `models` and the
/// rest.
#[cfg(feature = "keys")]
pub use azure_security_keyvault_keys as keys;
/// The `azure_security_keyvault_secrets` crate, for Key Vault secrets' `SecretClient`, `models`
/// and the rest.
#[cfg(feature = "secrets")]
pub use azure_security_keyvault_secrets as secrets;
/// The `azure_storage_blob` crate, for Blob Storage's clients, `models` and the rest.
#[cfg(feature = "blob")]
pub use azure_storage_blob as blob;
/// The `azure_storage_queue` crate, for Queue Storage's clients, `models` and the rest.
#[cfg(feature = "queue")]
pub use azure_storage_queue as queue;

macro_rules! services {
    ($($(#[$cfg:meta])? $name:ident $client:ty, $title:literal, $build:path;)*) => {
        impl Azure {
            $(
                $(#[$cfg])?
                #[doc = concat!("The application's ", $title, " client, built the first time it's asked for.")]
                ///
                /// # Errors
                ///
                /// Fails when the client can't be built, such as without its account's variables.
                pub async fn $name(&self) -> laravel::Result<Arc<$client>> {
                    self.client($build).await
                }
            )*
        }

        $(
            $(#[$cfg])?
            #[doc = concat!("The application's ", $title, " client, as [`Azure::", stringify!($name), "`] returns it.")]
            ///
            /// # Errors
            ///
            /// Fails when [`AzureServiceProvider`](crate::AzureServiceProvider) isn't registered, its
            /// credentials can't be built, or the client can't be built.
            ///
            /// # Panics
            ///
            /// Panics outside the application, as [`laravel::resolve`] does.
            pub async fn $name() -> laravel::Result<Arc<$client>> {
                laravel::resolve::<Azure>().await?.$name().await
            }
        )*
    };
}

services! {
    #[cfg(feature = "blob")] blob blob::BlobServiceClient, "Blob Storage", build::blob;
    #[cfg(feature = "cosmos")] cosmos cosmos::CosmosClient, "Cosmos DB", build::cosmos;
    #[cfg(feature = "eventhubs")] eventhubs_consumer eventhubs::ConsumerClient, "Event Hubs consumer", build::eventhubs_consumer;
    #[cfg(feature = "eventhubs")] eventhubs_producer eventhubs::ProducerClient, "Event Hubs producer", build::eventhubs_producer;
    #[cfg(feature = "keys")] keys keys::KeyClient, "Key Vault keys", build::keys;
    #[cfg(feature = "queue")] queue queue::QueueServiceClient, "Queue Storage", build::queue;
    #[cfg(feature = "secrets")] secrets secrets::SecretClient, "Key Vault secrets", build::secrets;
}

/// How each packaged client is built from the shared credentials, HTTP client and config.
#[allow(
    dead_code,
    reason = "without a service's feature, its builder isn't called"
)]
mod build {
    use laravel::Error;

    use crate::Azure;

    fn keyvault_url(azure: &Azure) -> laravel::Result<&str> {
        azure
            .config()
            .keyvault_url
            .as_deref()
            .ok_or_else(|| Error::msg("the Key Vault clients need AZURE_KEYVAULT_URL"))
    }

    #[cfg(feature = "eventhubs")]
    fn eventhub(azure: &Azure) -> laravel::Result<(&str, &str)> {
        let config = azure.config();
        config
            .eventhubs_namespace
            .as_deref()
            .zip(config.eventhubs_name.as_deref())
            .ok_or_else(|| {
                Error::msg(
                    "the Event Hubs clients need AZURE_EVENTHUBS_NAMESPACE and AZURE_EVENTHUBS_NAME",
                )
            })
    }

    #[cfg(feature = "blob")]
    pub(super) async fn blob(azure: &Azure) -> laravel::Result<crate::blob::BlobServiceClient> {
        use crate::blob::{BlobServiceClient, BlobServiceClientOptions};

        let account = super::storage::StorageAccount::of(azure.config())?;
        let options = BlobServiceClientOptions {
            client_options: account.client_options(azure),
            ..BlobServiceClientOptions::default()
        };

        Ok(BlobServiceClient::new(
            account.blob.clone(),
            account.credential(azure),
            Some(options),
        )?)
    }

    #[cfg(feature = "queue")]
    pub(super) async fn queue(azure: &Azure) -> laravel::Result<crate::queue::QueueServiceClient> {
        use crate::queue::{QueueServiceClient, QueueServiceClientOptions};

        let account = super::storage::StorageAccount::of(azure.config())?;
        let options = QueueServiceClientOptions {
            client_options: account.client_options(azure),
            ..QueueServiceClientOptions::default()
        };

        Ok(QueueServiceClient::new(
            account.queue.clone(),
            account.credential(azure),
            Some(options),
        )?)
    }

    #[cfg(feature = "secrets")]
    pub(super) async fn secrets(azure: &Azure) -> laravel::Result<crate::secrets::SecretClient> {
        use crate::secrets::{SecretClient, SecretClientOptions};

        let options = SecretClientOptions {
            client_options: azure.client_options(),
            ..SecretClientOptions::default()
        };

        Ok(SecretClient::new(
            keyvault_url(azure)?,
            azure.credential(),
            Some(options),
        )?)
    }

    #[cfg(feature = "keys")]
    pub(super) async fn keys(azure: &Azure) -> laravel::Result<crate::keys::KeyClient> {
        use crate::keys::{KeyClient, KeyClientOptions};

        let options = KeyClientOptions {
            client_options: azure.client_options(),
            ..KeyClientOptions::default()
        };

        Ok(KeyClient::new(
            keyvault_url(azure)?,
            azure.credential(),
            Some(options),
        )?)
    }

    /// Cosmos DB sends with its own HTTP client, which no option replaces, and reads the
    /// account's regions as it's built.
    #[cfg(feature = "cosmos")]
    pub(super) async fn cosmos(azure: &Azure) -> laravel::Result<crate::cosmos::CosmosClient> {
        use crate::cosmos::CosmosClientBuilder;

        let account = super::cosmos_account::account(azure.config(), azure.credential())?;
        let routing = super::cosmos_account::routing(azure.config());

        Ok(CosmosClientBuilder::new().build(account, routing).await?)
    }

    /// Event Hubs speaks AMQP, with a connection of its own, which it opens as it's built.
    #[cfg(feature = "eventhubs")]
    pub(super) async fn eventhubs_producer(
        azure: &Azure,
    ) -> laravel::Result<crate::eventhubs::ProducerClient> {
        let (namespace, eventhub) = eventhub(azure)?;

        Ok(crate::eventhubs::ProducerClient::builder()
            .open(namespace, eventhub, azure.credential())
            .await?)
    }

    /// The consumer of the `$Default` consumer group.
    #[cfg(feature = "eventhubs")]
    pub(super) async fn eventhubs_consumer(
        azure: &Azure,
    ) -> laravel::Result<crate::eventhubs::ConsumerClient> {
        let (namespace, eventhub) = eventhub(azure)?;

        Ok(crate::eventhubs::ConsumerClient::builder()
            .open(namespace, eventhub.to_owned(), azure.credential())
            .await?)
    }
}

#[cfg(test)]
mod tests {
    #[allow(
        unused_imports,
        reason = "without a service's feature, no test needs them"
    )]
    use crate::azure::tests::azure;

    #[cfg(any(feature = "blob", feature = "queue"))]
    #[laravel::test]
    async fn the_storage_clients_build_for_an_account_or_azurite() {
        for variables in [
            [("AZURE_STORAGE_ACCOUNT", "invoices")],
            [(
                "AZURE_STORAGE_CONNECTION_STRING",
                "UseDevelopmentStorage=true",
            )],
        ] {
            let azure = azure(&variables);
            #[cfg(feature = "blob")]
            azure.blob().await.unwrap();
            #[cfg(feature = "queue")]
            azure.queue().await.unwrap();
        }
    }

    #[cfg(any(feature = "secrets", feature = "keys"))]
    #[laravel::test]
    async fn the_key_vault_clients_build_for_a_vault() {
        let azure = azure(&[("AZURE_KEYVAULT_URL", "https://billing.vault.azure.net/")]);

        #[cfg(feature = "secrets")]
        azure.secrets().await.unwrap();
        #[cfg(feature = "keys")]
        azure.keys().await.unwrap();
    }

    #[cfg(feature = "blob")]
    #[laravel::test]
    async fn a_client_without_its_accounts_variables_says_which_it_needs() {
        let error = azure(&[]).blob().await.err().unwrap().to_string();

        assert!(error.contains("AZURE_STORAGE_ACCOUNT"), "{error}");
    }
}
