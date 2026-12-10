use std::sync::Arc;

use azure_core::credentials::TokenCredential;
use azure_data_cosmos::options::Region;
use azure_data_cosmos::{AccountEndpoint, AccountReference, RoutingStrategy};
use laravel::Error;

use crate::AzureConfig;

/// The Cosmos DB account of `AZURE_COSMOS_CONNECTION_STRING`, or of `AZURE_COSMOS_ENDPOINT`, with
/// its key, or else `credential`. An endpoint on `localhost` is the emulator, which the SDK lets
/// use plain HTTP.
pub(crate) fn account(
    config: &AzureConfig,
    credential: Arc<dyn TokenCredential>,
) -> laravel::Result<AccountReference> {
    let (endpoint, key) = match &config.cosmos_connection_string {
        Some(connection_string) => {
            let field = |name: &str| {
                connection_string
                    .split(';')
                    .filter_map(|field| field.split_once('='))
                    .find(|(field, _)| field.trim().eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.trim().to_owned())
            };
            let endpoint = field("AccountEndpoint").ok_or_else(|| {
                Error::msg("the Cosmos DB connection string has no AccountEndpoint")
            })?;
            (endpoint, field("AccountKey"))
        }
        None => (
            config.cosmos_endpoint.clone().ok_or_else(|| {
                Error::msg(
                    "the Cosmos DB client needs AZURE_COSMOS_ENDPOINT or \
                     AZURE_COSMOS_CONNECTION_STRING",
                )
            })?,
            config.cosmos_key.clone(),
        ),
    };
    let endpoint: AccountEndpoint = endpoint.parse().map_err(|error| {
        Error::msg(format!(
            "the Cosmos DB endpoint `{endpoint}` isn't a URL: {error}"
        ))
    })?;

    Ok(match key {
        Some(key) => AccountReference::with_authentication_key(endpoint, key),
        None => AccountReference::with_credential(endpoint, credential),
    })
}

/// The regions nearest `AZURE_COSMOS_REGION` first, or the account's own order.
pub(crate) fn routing(config: &AzureConfig) -> RoutingStrategy {
    match &config.cosmos_region {
        Some(region) => RoutingStrategy::ProximityTo(Region::from(region.clone())),
        None => RoutingStrategy::PreferredRegions(Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::read;

    /// The Cosmos DB emulator's key, which Microsoft publishes for it.
    const EMULATOR_KEY: &str =
        "C2y6yDjf5/R+ob0N8A7Cgv30VRDJIWEHLM+4QDU5DE2nQ9nDuVTqobD4b8mGGyPMbIZnqyMsEcaGQy67XIw/Jw==";

    fn account_of(variables: &[(&str, &str)]) -> laravel::Result<AccountReference> {
        let credential = azure_identity::DeveloperToolsCredential::new(None).unwrap();

        account(&read(variables), credential)
    }

    #[test]
    fn the_emulators_connection_string_authorizes_with_its_key() {
        let connection_string =
            format!("AccountEndpoint=http://localhost:8081/;AccountKey={EMULATOR_KEY};");
        let account =
            account_of(&[("AZURE_COSMOS_CONNECTION_STRING", &connection_string)]).unwrap();
        let debug = format!("{account:?}");

        assert!(
            debug.contains(r#"Domain("localhost")), port: Some(8081)"#),
            "{debug}"
        );
        assert!(debug.contains("credential: AccountKey(..)"), "{debug}");
        assert!(!debug.contains(EMULATOR_KEY), "{debug}");
    }

    #[test]
    fn an_endpoint_without_a_key_authorizes_with_the_shared_credentials() {
        let account = account_of(&[(
            "AZURE_COSMOS_ENDPOINT",
            "https://orders.documents.azure.com:443/",
        )])
        .unwrap();
        let debug = format!("{account:?}");

        assert!(
            debug.contains(r#"Domain("orders.documents.azure.com")"#),
            "{debug}"
        );
        assert!(debug.contains("credential: TokenCredential(..)"), "{debug}");
    }

    #[test]
    fn without_an_account_the_client_says_which_variables_it_needs() {
        let error = account_of(&[]).unwrap_err().to_string();
        assert!(error.contains("AZURE_COSMOS_ENDPOINT"), "{error}");

        let error = account_of(&[("AZURE_COSMOS_CONNECTION_STRING", "AccountKey=dGVzdC1rZXk=")])
            .unwrap_err()
            .to_string();
        assert!(error.contains("no AccountEndpoint"), "{error}");
        assert!(!error.contains("dGVzdC1rZXk"), "{error}");
    }

    #[test]
    fn azure_cosmos_region_puts_the_nearest_regions_first() {
        assert!(matches!(
            routing(&read(&[("AZURE_COSMOS_REGION", "westeurope")])),
            RoutingStrategy::ProximityTo(region) if region == Region::WEST_EUROPE
        ));
        assert!(matches!(
            routing(&read(&[])),
            RoutingStrategy::PreferredRegions(regions) if regions.is_empty()
        ));
    }
}
