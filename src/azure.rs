use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use azure_core::credentials::TokenCredential;
use azure_core::http::{ClientOptions, Transport};
use tokio::sync::OnceCell;

use crate::credential::Source;
use crate::http::LaravelHttpClient;
use crate::{AzureConfig, AzureHttpClient, sdk_http_client};

/// The application's Azure clients, which share the credentials and the HTTP client read from
/// [`AzureConfig`].
///
/// [`AzureServiceProvider`](crate::AzureServiceProvider) registers it as a singleton, so a handler
/// or command can take it as `Inject<Azure>`, and ask it for a client of each packaged service,
/// such as `azure.blob()` with the `blob` feature:
///
/// ```no_run
/// use laravel::container::Inject;
/// use laravel_azure::Azure;
///
/// async fn tenant(azure: Inject<Azure>) -> Option<String> {
///     azure.config().tenant_id.clone()
/// }
/// ```
#[derive(Debug)]
pub struct Azure {
    config: AzureConfig,
    source: Source,
    credential: Arc<dyn TokenCredential>,
    transport: Transport,
    clients: Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
}

impl Azure {
    /// Builds the credentials of the first credential in the chain, which fetch no token until a
    /// call needs one.
    pub(crate) fn new(config: AzureConfig) -> laravel::Result<Self> {
        crate::runtime::install();
        let transport = match config.http_client {
            AzureHttpClient::Laravel => Transport::new(Arc::new(LaravelHttpClient::new())),
            AzureHttpClient::Sdk => sdk_http_client(),
        };
        let source = Source::of(&config)?;
        let credential = source.credential(
            &config,
            ClientOptions {
                transport: Some(transport.clone()),
                ..ClientOptions::default()
            },
        )?;

        Ok(Self {
            config,
            source,
            credential,
            transport,
            clients: Mutex::default(),
        })
    }

    /// The config every client starts from.
    pub fn config(&self) -> &AzureConfig {
        &self.config
    }

    /// The credentials every client shares, which cache their tokens: the first of Azure
    /// Identity's default chain whose variables are set.
    ///
    /// 1. A service principal's secret: `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` and
    ///    `AZURE_CLIENT_SECRET`.
    /// 2. A service principal's certificate: `AZURE_CLIENT_CERTIFICATE_PATH` instead of the secret.
    /// 3. A workload identity, as on AKS: `AZURE_FEDERATED_TOKEN_FILE` instead of either.
    /// 4. Managed identity, where the platform sets `IDENTITY_ENDPOINT` or `MSI_ENDPOINT`, as App
    ///    Service, Functions and Container Apps do. With `AZURE_CLIENT_ID`, a user-assigned one.
    /// 5. The Azure CLI's login, or else the Azure Developer CLI's.
    ///
    /// `AZURE_TOKEN_CREDENTIALS=prod` ends the chain with managed identity instead, as on a
    /// virtual machine, and `dev` keeps only the developer tools. A credential's name, such as
    /// `ManagedIdentityCredential`, picks that one.
    pub fn credential(&self) -> Arc<dyn TokenCredential> {
        self.credential.clone()
    }

    /// The credential's name in Azure Identity, such as `ClientSecretCredential`.
    pub(crate) fn credential_name(&self) -> &'static str {
        self.source.name()
    }

    /// The options every packaged client starts from, with the HTTP client of
    /// [`http_client`](AzureConfig::http_client), for a client this crate doesn't package.
    pub fn client_options(&self) -> ClientOptions {
        ClientOptions {
            transport: Some(self.transport.clone()),
            ..ClientOptions::default()
        }
    }

    /// The client of type `C`, which `new` builds the first time it's asked for. Later calls
    /// return that client, whatever `new` they pass. A build that fails is tried again on the
    /// next call.
    ///
    /// For a service this crate doesn't package, pass an async closure that builds its client
    /// from [`credential`](Self::credential) and [`client_options`](Self::client_options), as
    /// [`client`](crate::client) shows. A packaged service's method, such as `blob`, keeps its
    /// client in the same place, so it returns whichever client of its type was built first.
    ///
    /// # Errors
    ///
    /// Fails when `new` fails.
    pub async fn client<C, E>(
        &self,
        new: impl AsyncFnOnce(&Self) -> Result<C, E>,
    ) -> laravel::Result<Arc<C>>
    where
        C: Send + Sync + 'static,
        laravel::Error: From<E>,
    {
        let cell = self
            .clients
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(TypeId::of::<C>())
            .or_insert_with(|| Arc::new(OnceCell::<Arc<C>>::new()))
            .clone()
            .downcast::<OnceCell<Arc<C>>>()
            .expect("each client is kept under its own type");

        let client = cell
            .get_or_try_init(|| async move { Ok::<_, laravel::Error>(Arc::new(new(self).await?)) })
            .await?;

        Ok(client.clone())
    }
}

/// The application's client of type `C`, as [`Azure::client`] returns it, for a service this
/// crate doesn't package, such as Key Vault certificates:
///
/// ```ignore
/// use azure_security_keyvault_certificates::{CertificateClient, CertificateClientOptions};
///
/// let certificates = laravel_azure::client(async |azure| {
///     CertificateClient::new(
///         "https://my-vault.vault.azure.net/",
///         azure.credential(),
///         Some(CertificateClientOptions {
///             client_options: azure.client_options(),
///             ..Default::default()
///         }),
///     )
/// })
/// .await?;
/// ```
///
/// # Errors
///
/// Fails when [`AzureServiceProvider`](crate::AzureServiceProvider) isn't registered, its
/// credentials can't be built, or `new` fails.
///
/// # Panics
///
/// Panics outside the application, as [`laravel::resolve`] does.
pub async fn client<C, E>(new: impl AsyncFnOnce(&Azure) -> Result<C, E>) -> laravel::Result<Arc<C>>
where
    C: Send + Sync + 'static,
    laravel::Error: From<E>,
{
    laravel::resolve::<Azure>().await?.client(new).await
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::config::tests::read;

    /// The service, with a test service principal and `variables`.
    pub(crate) fn azure(variables: &[(&str, &str)]) -> Azure {
        let mut variables = variables.to_vec();
        variables.extend([
            ("AZURE_TENANT_ID", "test-tenant"),
            ("AZURE_CLIENT_ID", "test-client"),
            ("AZURE_CLIENT_SECRET", "test-secret"),
        ]);

        Azure::new(read(&variables)).unwrap()
    }

    struct Tables(usize);

    struct ServiceBus;

    #[laravel::test]
    async fn each_type_of_client_is_built_once() {
        let azure = azure(&[]);
        let built = AtomicUsize::new(0);
        let new =
            async |_: &Azure| Ok::<_, laravel::Error>(Tables(built.fetch_add(1, Ordering::SeqCst)));

        assert_eq!(azure.client(new).await.unwrap().0, 0);
        assert_eq!(azure.client(new).await.unwrap().0, 0);
        assert_eq!(built.load(Ordering::SeqCst), 1);

        azure
            .client(async |_| Ok::<_, laravel::Error>(ServiceBus))
            .await
            .unwrap();
        assert_eq!(azure.client(new).await.unwrap().0, 0);
        assert_eq!(built.load(Ordering::SeqCst), 1);
    }

    #[laravel::test]
    async fn a_client_that_fails_to_build_is_built_again_next_time() {
        let azure = azure(&[]);

        let error = azure
            .client(async |_| Err::<ServiceBus, _>(laravel::Error::msg("no network")))
            .await;
        assert!(error.is_err());

        azure
            .client(async |_| Ok::<_, laravel::Error>(ServiceBus))
            .await
            .unwrap();
    }

    #[test]
    fn the_credentials_are_the_chains_first() {
        assert_eq!(azure(&[]).credential_name(), "ClientSecretCredential");
        assert_eq!(
            Azure::new(read(&[])).unwrap().credential_name(),
            "DeveloperToolsCredential"
        );
    }

    #[test]
    fn the_secret_stays_out_of_debug_output() {
        let debug = format!("{:?}", azure(&[]));

        assert!(!debug.contains("test-secret"), "{debug}");
    }
}
