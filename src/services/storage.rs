use std::collections::HashMap;
use std::sync::Arc;

use azure_core::credentials::{Secret, TokenCredential};
use azure_core::http::{ClientOptions, Url};
use laravel::Error;

use super::shared_key::SharedKeyPolicy;
use crate::{Azure, AzureConfig};

/// Azurite's account, which Microsoft publishes for the emulator: `UseDevelopmentStorage=true`.
const AZURITE_ACCOUNT: &str = "devstoreaccount1";
const AZURITE_KEY: &str =
    "Eby8vdM02xNOcqFlqUwJPLlmEtlCDXJ1OUzFT50uSRZ6IFsuFq2UVErCz4I6tq/K1SZFPTOtr/KBHBeksoGMGw==";

/// A storage account's Blob and Queue endpoints, and how requests to them are authorized.
#[derive(Debug)]
pub(crate) struct StorageAccount {
    pub(crate) blob: Url,
    #[cfg_attr(
        not(feature = "queue"),
        allow(dead_code, reason = "only the Queue client reads it")
    )]
    pub(crate) queue: Url,
    /// The account's name and key, which sign each request with Shared Key, or `None` for the
    /// shared credentials' Entra ID token, or for the SAS token in the endpoints.
    pub(crate) key: Option<(String, Secret)>,
}

impl StorageAccount {
    /// The account of `AZURE_STORAGE_CONNECTION_STRING`, or of `AZURE_STORAGE_ACCOUNT` with its
    /// key or SAS token, if any.
    pub(crate) fn of(config: &AzureConfig) -> laravel::Result<Self> {
        if let Some(connection_string) = &config.storage_connection_string {
            return Self::parse(connection_string);
        }
        let Some(name) = &config.storage_account else {
            return Err(Error::msg(
                "the storage clients need AZURE_STORAGE_ACCOUNT or AZURE_STORAGE_CONNECTION_STRING",
            ));
        };

        Self::new(
            &format!("https://{name}.blob.core.windows.net"),
            &format!("https://{name}.queue.core.windows.net"),
            config
                .storage_key
                .clone()
                .map(|key| (name.clone(), key.into())),
            config.storage_sas_token.as_deref(),
        )
    }

    /// The account of a connection string, as Microsoft's tools read it: Azurite's for
    /// `UseDevelopmentStorage=true`, or an account's endpoints and its key or SAS token.
    fn parse(connection_string: &str) -> laravel::Result<Self> {
        let fields: HashMap<_, _> = connection_string
            .split(';')
            .filter_map(|field| field.split_once('='))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim()))
            .collect();
        let field = |name: &str| fields.get(name).copied().filter(|value| !value.is_empty());

        if field("usedevelopmentstorage").is_some_and(|value| value.eq_ignore_ascii_case("true")) {
            let host = field("developmentstorageproxyuri").unwrap_or("http://127.0.0.1");
            let host = host.trim_end_matches('/');

            return Self::new(
                &format!("{host}:10000/{AZURITE_ACCOUNT}"),
                &format!("{host}:10001/{AZURITE_ACCOUNT}"),
                Some((AZURITE_ACCOUNT.to_owned(), AZURITE_KEY.into())),
                None,
            );
        }

        let name = field("accountname");
        let endpoint = |service: &str| match field(&format!("{service}endpoint")) {
            Some(endpoint) => Ok(endpoint.to_owned()),
            None => {
                let name = name.ok_or_else(|| {
                    Error::msg(format!(
                        "the storage connection string has neither AccountName nor {}Endpoint",
                        if service == "blob" { "Blob" } else { "Queue" }
                    ))
                })?;
                Ok::<_, Error>(format!(
                    "{}://{name}.{service}.{}",
                    field("defaultendpointsprotocol").unwrap_or("https"),
                    field("endpointsuffix").unwrap_or("core.windows.net")
                ))
            }
        };
        let key = match (name, field("accountkey")) {
            (Some(name), Some(key)) => Some((name.to_owned(), key.to_owned().into())),
            (None, Some(_)) => {
                return Err(Error::msg(
                    "the storage connection string has an AccountKey but no AccountName",
                ));
            }
            _ => None,
        };

        Self::new(
            &endpoint("blob")?,
            &endpoint("queue")?,
            key,
            field("sharedaccesssignature"),
        )
    }

    /// The options of the account's clients: the shared ones, and Shared Key's signature with a
    /// key.
    pub(crate) fn client_options(&self, azure: &Azure) -> ClientOptions {
        let mut options = azure.client_options();
        if let Some((name, key)) = &self.key {
            options
                .per_try_policies
                .push(SharedKeyPolicy::new(name.clone(), key.clone()));
        }

        options
    }

    /// The shared credentials, unless a key or the SAS token in the endpoints authorizes the
    /// requests.
    pub(crate) fn credential(&self, azure: &Azure) -> Option<Arc<dyn TokenCredential>> {
        (self.key.is_none() && self.blob.query().is_none()).then(|| azure.credential())
    }

    fn new(
        blob: &str,
        queue: &str,
        key: Option<(String, Secret)>,
        sas: Option<&str>,
    ) -> laravel::Result<Self> {
        let endpoint = |endpoint: &str| {
            // The clients add each container, blob or queue as a path segment of their own.
            let mut url = Url::parse(endpoint.trim_end_matches('/')).map_err(|error| {
                Error::msg(format!(
                    "the storage endpoint `{endpoint}` isn't a URL: {error}"
                ))
            })?;
            if let Some(sas) = sas {
                url.set_query(Some(sas.trim_start_matches('?')));
            }
            Ok::<_, Error>(url)
        };

        Ok(Self {
            blob: endpoint(blob)?,
            queue: endpoint(queue)?,
            key: key.filter(|_| sas.is_none()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::read;

    fn account(variables: &[(&str, &str)]) -> StorageAccount {
        StorageAccount::of(&read(variables)).unwrap()
    }

    fn connection_string(value: &str) -> laravel::Result<StorageAccount> {
        StorageAccount::of(&read(&[("AZURE_STORAGE_CONNECTION_STRING", value)]))
    }

    #[test]
    fn an_account_name_signs_in_with_entra_id_at_the_public_endpoints() {
        let account = account(&[("AZURE_STORAGE_ACCOUNT", "invoices")]);

        assert_eq!(
            account.blob.as_str(),
            "https://invoices.blob.core.windows.net/"
        );
        assert_eq!(
            account.queue.as_str(),
            "https://invoices.queue.core.windows.net/"
        );
        assert_eq!(account.key, None);
    }

    #[test]
    fn a_key_signs_with_shared_key_and_a_sas_token_goes_on_the_endpoints() {
        let keyed = account(&[
            ("AZURE_STORAGE_ACCOUNT", "invoices"),
            ("AZURE_STORAGE_KEY", "dGVzdC1rZXk="),
        ]);
        assert_eq!(
            keyed.key,
            Some(("invoices".to_owned(), "dGVzdC1rZXk=".into()))
        );

        let shared = account(&[
            ("AZURE_STORAGE_ACCOUNT", "invoices"),
            (
                "AZURE_STORAGE_SAS_TOKEN",
                "?sv=2022-11-02&sig=test-signature",
            ),
        ]);
        assert_eq!(
            shared.blob.as_str(),
            "https://invoices.blob.core.windows.net/?sv=2022-11-02&sig=test-signature"
        );
        assert_eq!(shared.key, None);
    }

    #[test]
    fn use_development_storage_is_azurites_well_known_account() {
        let azurite = connection_string("UseDevelopmentStorage=true").unwrap();
        assert_eq!(
            azurite.blob.as_str(),
            "http://127.0.0.1:10000/devstoreaccount1"
        );
        assert_eq!(
            azurite.queue.as_str(),
            "http://127.0.0.1:10001/devstoreaccount1"
        );
        assert_eq!(
            azurite.key,
            Some((AZURITE_ACCOUNT.to_owned(), AZURITE_KEY.into()))
        );

        let proxied = connection_string(
            "UseDevelopmentStorage=true;DevelopmentStorageProxyUri=http://azurite",
        )
        .unwrap();
        assert_eq!(
            proxied.blob.as_str(),
            "http://azurite:10000/devstoreaccount1"
        );
    }

    #[test]
    fn a_connection_string_gives_the_account_its_endpoints_and_its_key() {
        let account = connection_string(
            "DefaultEndpointsProtocol=https;AccountName=invoices;AccountKey=dGVzdC1rZXk=;\
             EndpointSuffix=core.chinacloudapi.cn",
        )
        .unwrap();
        assert_eq!(
            account.blob.as_str(),
            "https://invoices.blob.core.chinacloudapi.cn/"
        );
        assert_eq!(
            account.key,
            Some(("invoices".to_owned(), "dGVzdC1rZXk=".into()))
        );

        let azurite = connection_string(&format!(
            "DefaultEndpointsProtocol=http;AccountName={AZURITE_ACCOUNT};AccountKey={AZURITE_KEY};\
             BlobEndpoint=http://azurite:10000/{AZURITE_ACCOUNT};\
             QueueEndpoint=http://azurite:10001/{AZURITE_ACCOUNT};"
        ))
        .unwrap();
        assert_eq!(
            azurite.queue.as_str(),
            "http://azurite:10001/devstoreaccount1"
        );

        let sas = connection_string(
            "BlobEndpoint=https://invoices.blob.core.windows.net/;\
             QueueEndpoint=https://invoices.queue.core.windows.net/;\
             SharedAccessSignature=sv=2022-11-02&sig=test-signature",
        )
        .unwrap();
        assert_eq!(
            sas.queue.as_str(),
            "https://invoices.queue.core.windows.net/?sv=2022-11-02&sig=test-signature"
        );
        assert_eq!(sas.key, None);
    }

    #[test]
    fn a_connection_string_that_names_no_account_says_so_without_its_key() {
        let error = connection_string("AccountKey=dGVzdC1rZXk=")
            .unwrap_err()
            .to_string();

        assert!(error.contains("no AccountName"), "{error}");
        assert!(!error.contains("dGVzdC1rZXk"), "{error}");

        let error = StorageAccount::of(&read(&[])).unwrap_err().to_string();
        assert!(error.contains("AZURE_STORAGE_ACCOUNT"), "{error}");
    }
}
