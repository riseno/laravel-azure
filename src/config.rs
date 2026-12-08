use std::fmt;
use std::str::FromStr;

use laravel::config::Section;

/// The credentials, endpoints and accounts every client shares, read from the variables Microsoft's
/// own tools read.
///
/// Set fields in `with_config` to override the environment. Which credentials the clients use,
/// [`credential`](crate::Azure::credential) says: the first of Azure Identity's default chain
/// whose variables are set.
#[derive(Clone, Section)]
pub struct AzureConfig {
    /// The tenant of a service principal or a workload identity, read from `AZURE_TENANT_ID`.
    #[env("AZURE_TENANT_ID")]
    pub tenant_id: Option<String>,
    /// The client ID of a service principal or a workload identity, or of a user-assigned managed
    /// identity, read from `AZURE_CLIENT_ID`.
    #[env("AZURE_CLIENT_ID")]
    pub client_id: Option<String>,
    /// A service principal's secret, read from `AZURE_CLIENT_SECRET`.
    #[env("AZURE_CLIENT_SECRET")]
    pub client_secret: Option<String>,
    /// A service principal's certificate, a PKCS #12 file with its private key, read from
    /// `AZURE_CLIENT_CERTIFICATE_PATH`. It needs the `certificate` feature.
    #[env("AZURE_CLIENT_CERTIFICATE_PATH")]
    pub client_certificate_path: Option<String>,
    /// The certificate's password, read from `AZURE_CLIENT_CERTIFICATE_PASSWORD`.
    #[env("AZURE_CLIENT_CERTIFICATE_PASSWORD")]
    pub client_certificate_password: Option<String>,
    /// The token file of a workload identity, which AKS sets in `AZURE_FEDERATED_TOKEN_FILE`.
    #[env("AZURE_FEDERATED_TOKEN_FILE")]
    pub federated_token_file: Option<String>,
    /// The endpoint App Service, Functions and Container Apps give their managed identity, read
    /// from `IDENTITY_ENDPOINT` or `MSI_ENDPOINT` only to pick managed identity.
    #[env("IDENTITY_ENDPOINT", "MSI_ENDPOINT")]
    pub managed_identity_endpoint: Option<String>,
    /// Which credentials the chain may use, read from `AZURE_TOKEN_CREDENTIALS`.
    #[env("AZURE_TOKEN_CREDENTIALS")]
    pub token_credentials: Option<TokenCredentials>,
    /// A storage account's connection string, such as `UseDevelopmentStorage=true` for Azurite,
    /// read from `AZURE_STORAGE_CONNECTION_STRING`. It wins over the other storage variables.
    #[env("AZURE_STORAGE_CONNECTION_STRING")]
    pub storage_connection_string: Option<String>,
    /// The storage account of the Blob and Queue clients, read from `AZURE_STORAGE_ACCOUNT`.
    #[env("AZURE_STORAGE_ACCOUNT")]
    pub storage_account: Option<String>,
    /// The account's key, which signs requests with Shared Key instead of the credentials, read
    /// from `AZURE_STORAGE_KEY`.
    #[env("AZURE_STORAGE_KEY")]
    pub storage_key: Option<String>,
    /// A SAS token for the account, which authorizes requests instead of the credentials, read from
    /// `AZURE_STORAGE_SAS_TOKEN`.
    #[env("AZURE_STORAGE_SAS_TOKEN")]
    pub storage_sas_token: Option<String>,
    /// The vault of the Key Vault clients, such as `https://my-vault.vault.azure.net/`, read from
    /// `AZURE_KEYVAULT_URL`.
    #[env("AZURE_KEYVAULT_URL")]
    pub keyvault_url: Option<String>,
    /// A Cosmos DB account's connection string, such as the emulator's, read from
    /// `AZURE_COSMOS_CONNECTION_STRING`. It wins over the endpoint and the key.
    #[env("AZURE_COSMOS_CONNECTION_STRING")]
    pub cosmos_connection_string: Option<String>,
    /// The Cosmos DB account, such as `https://my-account.documents.azure.com:443/`, read from
    /// `AZURE_COSMOS_ENDPOINT`.
    #[env("AZURE_COSMOS_ENDPOINT")]
    pub cosmos_endpoint: Option<String>,
    /// The account's key, which authorizes requests instead of the credentials, read from
    /// `AZURE_COSMOS_KEY`.
    #[env("AZURE_COSMOS_KEY")]
    pub cosmos_key: Option<String>,
    /// The region the Cosmos DB client prefers, and those nearest it, such as `westeurope`, read
    /// from `AZURE_COSMOS_REGION`. Without one, the account's own order.
    #[env("AZURE_COSMOS_REGION")]
    pub cosmos_region: Option<String>,
    /// The Event Hubs namespace, such as `my-namespace.servicebus.windows.net`, read from
    /// `AZURE_EVENTHUBS_NAMESPACE`.
    #[env("AZURE_EVENTHUBS_NAMESPACE")]
    pub eventhubs_namespace: Option<String>,
    /// The event hub, read from `AZURE_EVENTHUBS_NAME`.
    #[env("AZURE_EVENTHUBS_NAME")]
    pub eventhubs_name: Option<String>,
    /// The HTTP client every client sends its requests with, read from `AZURE_HTTP_CLIENT`.
    #[env("AZURE_HTTP_CLIENT")]
    pub http_client: AzureHttpClient,
}

/// Which credentials Azure Identity's default chain may use, as `AZURE_TOKEN_CREDENTIALS` names
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenCredentials {
    /// `dev`: the Azure CLI's login, or the Azure Developer CLI's.
    Dev,
    /// `prod`: a service principal, a workload identity, or else managed identity, as on a virtual
    /// machine, which has no variable to say so.
    Prod,
    /// `EnvironmentCredential`: the service principal of `AZURE_CLIENT_SECRET` or
    /// `AZURE_CLIENT_CERTIFICATE_PATH`.
    Environment,
    /// `WorkloadIdentityCredential`: the workload identity of `AZURE_FEDERATED_TOKEN_FILE`.
    WorkloadIdentity,
    /// `ManagedIdentityCredential`: the managed identity, user-assigned with `AZURE_CLIENT_ID`.
    ManagedIdentity,
    /// `AzureCliCredential`: the Azure CLI's login.
    AzureCli,
    /// `AzureDeveloperCliCredential`: the Azure Developer CLI's login.
    AzureDeveloperCli,
}

/// Parses `dev`, `prod`, or a credential's name, such as `ManagedIdentityCredential`, in any
/// letter case.
impl FromStr for TokenCredentials {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "dev" => Ok(Self::Dev),
            "prod" => Ok(Self::Prod),
            "environmentcredential" => Ok(Self::Environment),
            "workloadidentitycredential" => Ok(Self::WorkloadIdentity),
            "managedidentitycredential" => Ok(Self::ManagedIdentity),
            "azureclicredential" => Ok(Self::AzureCli),
            "azuredeveloperclicredential" => Ok(Self::AzureDeveloperCli),
            _ => Err(format!(
                "`{value}` isn't one of: dev, prod, EnvironmentCredential, \
                 WorkloadIdentityCredential, ManagedIdentityCredential, AzureCliCredential, \
                 AzureDeveloperCliCredential"
            )),
        }
    }
}

/// The HTTP client that sends the Azure SDK's requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AzureHttpClient {
    /// Laravel's, so `client::fake()` answers the requests and each one is an `http_client` span,
    /// within the application only.
    #[default]
    Laravel,
    /// The Azure SDK's own, as [`sdk_http_client`](crate::sdk_http_client) builds it, which
    /// streams request bodies, from anywhere.
    Sdk,
}

/// Parses `laravel` or `sdk`, in any letter case.
impl FromStr for AzureHttpClient {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "laravel" => Ok(Self::Laravel),
            "sdk" => Ok(Self::Sdk),
            _ => Err(format!("`{value}` isn't one of: laravel, sdk")),
        }
    }
}

/// Leaves out the secrets, the keys, the SAS token, and the connection strings, which hold keys.
impl fmt::Debug for AzureConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hidden = |value: &Option<String>| value.as_ref().map(|_| "[hidden]");

        f.debug_struct("AzureConfig")
            .field("tenant_id", &self.tenant_id)
            .field("client_id", &self.client_id)
            .field("client_secret", &hidden(&self.client_secret))
            .field("client_certificate_path", &self.client_certificate_path)
            .field(
                "client_certificate_password",
                &hidden(&self.client_certificate_password),
            )
            .field("federated_token_file", &self.federated_token_file)
            .field("managed_identity_endpoint", &self.managed_identity_endpoint)
            .field("token_credentials", &self.token_credentials)
            .field(
                "storage_connection_string",
                &hidden(&self.storage_connection_string),
            )
            .field("storage_account", &self.storage_account)
            .field("storage_key", &hidden(&self.storage_key))
            .field("storage_sas_token", &hidden(&self.storage_sas_token))
            .field("keyvault_url", &self.keyvault_url)
            .field(
                "cosmos_connection_string",
                &hidden(&self.cosmos_connection_string),
            )
            .field("cosmos_endpoint", &self.cosmos_endpoint)
            .field("cosmos_key", &hidden(&self.cosmos_key))
            .field("cosmos_region", &self.cosmos_region)
            .field("eventhubs_namespace", &self.eventhubs_namespace)
            .field("eventhubs_name", &self.eventhubs_name)
            .field("http_client", &self.http_client)
            .finish()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use laravel::config::Env;

    use super::*;

    pub(crate) fn read(variables: &[(&str, &str)]) -> AzureConfig {
        AzureConfig::from_env(&Env::from_iter(variables.iter().copied()))
    }

    #[test]
    fn the_service_principal_comes_from_the_azure_variables() {
        let config = read(&[
            ("AZURE_TENANT_ID", "test-tenant"),
            ("AZURE_CLIENT_ID", "test-client"),
            ("AZURE_CLIENT_SECRET", "test-secret"),
        ]);

        assert_eq!(config.tenant_id.as_deref(), Some("test-tenant"));
        assert_eq!(config.client_id.as_deref(), Some("test-client"));
        assert_eq!(config.client_secret.as_deref(), Some("test-secret"));
    }

    #[test]
    fn identity_endpoint_wins_over_msi_endpoint() {
        let config = read(&[
            ("MSI_ENDPOINT", "http://127.0.0.1:41741/msi"),
            ("IDENTITY_ENDPOINT", "http://127.0.0.1:42356/msi/token"),
        ]);
        assert_eq!(
            config.managed_identity_endpoint.as_deref(),
            Some("http://127.0.0.1:42356/msi/token")
        );

        let config = read(&[("MSI_ENDPOINT", "http://127.0.0.1:41741/msi")]);
        assert_eq!(
            config.managed_identity_endpoint.as_deref(),
            Some("http://127.0.0.1:41741/msi")
        );
    }

    #[test]
    fn azure_token_credentials_takes_microsofts_names_in_any_case() {
        let parsed = |value: &str| read(&[("AZURE_TOKEN_CREDENTIALS", value)]).token_credentials;

        assert_eq!(parsed("dev"), Some(TokenCredentials::Dev));
        assert_eq!(parsed("PROD"), Some(TokenCredentials::Prod));
        assert_eq!(
            parsed("ManagedIdentityCredential"),
            Some(TokenCredentials::ManagedIdentity)
        );
        assert_eq!(
            parsed("azureclicredential"),
            Some(TokenCredentials::AzureCli)
        );

        let env = Env::from_iter([("AZURE_TOKEN_CREDENTIALS", "VisualStudioCredential")]);
        assert_eq!(AzureConfig::from_env(&env).token_credentials, None);
        let problems = env.validate().unwrap_err().to_string();
        assert!(problems.contains("isn't one of: dev, prod"), "{problems}");
    }

    #[test]
    fn laravels_http_client_sends_the_requests_unless_azure_http_client_says_sdk() {
        assert_eq!(read(&[]).http_client, AzureHttpClient::Laravel);
        assert_eq!(
            read(&[("AZURE_HTTP_CLIENT", "SDK")]).http_client,
            AzureHttpClient::Sdk
        );

        let env = Env::from_iter([("AZURE_HTTP_CLIENT", "curl")]);
        assert_eq!(
            AzureConfig::from_env(&env).http_client,
            AzureHttpClient::Laravel
        );
        let problems = env.validate().unwrap_err().to_string();
        assert!(
            problems.contains("isn't one of: laravel, sdk"),
            "{problems}"
        );
    }

    #[test]
    fn secrets_keys_and_connection_strings_stay_out_of_debug_output() {
        let config = read(&[
            ("AZURE_CLIENT_SECRET", "test-secret"),
            ("AZURE_CLIENT_CERTIFICATE_PASSWORD", "test-password"),
            (
                "AZURE_STORAGE_CONNECTION_STRING",
                "AccountName=test;AccountKey=test-storage-key",
            ),
            ("AZURE_STORAGE_KEY", "test-storage-key"),
            (
                "AZURE_STORAGE_SAS_TOKEN",
                "sv=2022-11-02&sig=test-signature",
            ),
            (
                "AZURE_COSMOS_CONNECTION_STRING",
                "AccountEndpoint=https://test.documents.azure.com/;AccountKey=test-cosmos-key",
            ),
            ("AZURE_COSMOS_KEY", "test-cosmos-key"),
            ("AZURE_STORAGE_ACCOUNT", "test"),
        ]);
        let debug = format!("{config:?}");

        for secret in [
            "test-secret",
            "test-password",
            "test-storage-key",
            "test-signature",
            "test-cosmos-key",
        ] {
            assert!(!debug.contains(secret), "{secret} in {debug}");
        }
        assert!(
            debug.contains(r#"storage_account: Some("test")"#),
            "{debug}"
        );
        assert!(
            debug.contains(r#"storage_key: Some("[hidden]")"#),
            "{debug}"
        );
    }
}
