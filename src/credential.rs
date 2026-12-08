use std::sync::Arc;

use azure_core::credentials::TokenCredential;
use azure_core::http::ClientOptions;
use azure_identity::{
    AzureCliCredential, AzureDeveloperCliCredential, ClientAssertionCredentialOptions,
    ClientSecretCredential, ClientSecretCredentialOptions, DeveloperToolsCredential,
    ManagedIdentityCredential, ManagedIdentityCredentialOptions, UserAssignedId,
    WorkloadIdentityCredential, WorkloadIdentityCredentialOptions,
};
use laravel::Error;

use crate::{AzureConfig, TokenCredentials};

/// The credential the clients share, as Azure Identity's default chain picks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    ClientSecret,
    ClientCertificate,
    WorkloadIdentity,
    ManagedIdentity,
    /// The Azure CLI's login, or else the Azure Developer CLI's.
    DeveloperTools,
    AzureCli,
    AzureDeveloperCli,
}

impl Source {
    /// The first credential of the default chain whose variables are set: a service principal's
    /// secret or certificate, a workload identity, managed identity where the platform says it
    /// has one, and the developer tools' login. `AZURE_TOKEN_CREDENTIALS` narrows the chain.
    pub(crate) fn of(config: &AzureConfig) -> laravel::Result<Self> {
        let principal = config.tenant_id.is_some() && config.client_id.is_some();
        let environment = if !principal {
            None
        } else if config.client_secret.is_some() {
            Some(Self::ClientSecret)
        } else if config.client_certificate_path.is_some() {
            Some(Self::ClientCertificate)
        } else {
            None
        };
        let workload =
            (principal && config.federated_token_file.is_some()).then_some(Self::WorkloadIdentity);
        let deployed = environment.or(workload);

        Ok(match config.token_credentials {
            None => deployed
                .or(config
                    .managed_identity_endpoint
                    .as_ref()
                    .map(|_| Self::ManagedIdentity))
                .unwrap_or(Self::DeveloperTools),
            Some(TokenCredentials::Dev) => Self::DeveloperTools,
            Some(TokenCredentials::Prod) => deployed.unwrap_or(Self::ManagedIdentity),
            Some(TokenCredentials::Environment) => environment.ok_or_else(|| {
                Error::msg(
                    "AZURE_TOKEN_CREDENTIALS=EnvironmentCredential needs AZURE_TENANT_ID, \
                     AZURE_CLIENT_ID, and AZURE_CLIENT_SECRET or AZURE_CLIENT_CERTIFICATE_PATH",
                )
            })?,
            Some(TokenCredentials::WorkloadIdentity) => workload.ok_or_else(|| {
                Error::msg(
                    "AZURE_TOKEN_CREDENTIALS=WorkloadIdentityCredential needs AZURE_TENANT_ID, \
                     AZURE_CLIENT_ID and AZURE_FEDERATED_TOKEN_FILE",
                )
            })?,
            Some(TokenCredentials::ManagedIdentity) => Self::ManagedIdentity,
            Some(TokenCredentials::AzureCli) => Self::AzureCli,
            Some(TokenCredentials::AzureDeveloperCli) => Self::AzureDeveloperCli,
        })
    }

    /// The credential's name in Azure Identity.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::ClientSecret => "ClientSecretCredential",
            Self::ClientCertificate => "ClientCertificateCredential",
            Self::WorkloadIdentity => "WorkloadIdentityCredential",
            Self::ManagedIdentity => "ManagedIdentityCredential",
            Self::DeveloperTools => "DeveloperToolsCredential",
            Self::AzureCli => "AzureCliCredential",
            Self::AzureDeveloperCli => "AzureDeveloperCliCredential",
        }
    }

    /// Builds the credential, which fetches no token until a call needs one. `client_options`
    /// sends its token requests.
    pub(crate) fn credential(
        self,
        config: &AzureConfig,
        client_options: ClientOptions,
    ) -> laravel::Result<Arc<dyn TokenCredential>> {
        // `of` picks a service principal's credential only with its tenant and client ID.
        let tenant_id = || config.tenant_id.clone().unwrap_or_default();
        let client_id = || config.client_id.clone().unwrap_or_default();

        Ok(match self {
            Self::ClientSecret => ClientSecretCredential::new(
                &tenant_id(),
                client_id(),
                config.client_secret.clone().unwrap_or_default().into(),
                Some(ClientSecretCredentialOptions { client_options }),
            )?,
            Self::ClientCertificate => certificate(config, client_options)?,
            Self::WorkloadIdentity => {
                WorkloadIdentityCredential::new(Some(WorkloadIdentityCredentialOptions {
                    credential_options: ClientAssertionCredentialOptions { client_options },
                    client_id: Some(client_id()),
                    tenant_id: Some(tenant_id()),
                    token_file_path: config.federated_token_file.clone().map(Into::into),
                }))?
            }
            Self::ManagedIdentity => {
                ManagedIdentityCredential::new(Some(ManagedIdentityCredentialOptions {
                    user_assigned_id: config.client_id.clone().map(UserAssignedId::ClientId),
                    client_options,
                }))?
            }
            Self::DeveloperTools => DeveloperToolsCredential::new(None)?,
            Self::AzureCli => AzureCliCredential::new(None)?,
            Self::AzureDeveloperCli => AzureDeveloperCliCredential::new(None)?,
        })
    }
}

#[cfg(feature = "certificate")]
fn certificate(
    config: &AzureConfig,
    client_options: ClientOptions,
) -> laravel::Result<Arc<dyn TokenCredential>> {
    use azure_identity::{ClientCertificateCredential, ClientCertificateCredentialOptions};

    let path = config.client_certificate_path.clone().unwrap_or_default();
    let certificate = std::fs::read(&path).map_err(|error| {
        Error::msg(format!(
            "the Azure client certificate `{path}` can't be read: {error}"
        ))
    })?;

    Ok(ClientCertificateCredential::new(
        config.tenant_id.clone().unwrap_or_default(),
        config.client_id.clone().unwrap_or_default(),
        certificate.into(),
        Some(ClientCertificateCredentialOptions {
            client_options,
            password: config.client_certificate_password.clone().map(Into::into),
        }),
    )?)
}

#[cfg(not(feature = "certificate"))]
fn certificate(_: &AzureConfig, _: ClientOptions) -> laravel::Result<Arc<dyn TokenCredential>> {
    Err(Error::msg(
        "AZURE_CLIENT_CERTIFICATE_PATH needs laravel-azure's `certificate` feature",
    ))
}

#[cfg(test)]
mod tests {
    use azure_core::http::Transport;

    use super::*;
    use crate::config::tests::read;
    use crate::http::LaravelHttpClient;

    const PRINCIPAL: [(&str, &str); 2] = [
        ("AZURE_TENANT_ID", "test-tenant"),
        ("AZURE_CLIENT_ID", "test-client"),
    ];

    fn source(variables: &[(&str, &str)]) -> laravel::Result<Source> {
        Source::of(&read(variables))
    }

    fn with_principal<'a>(variables: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
        PRINCIPAL.iter().chain(variables).copied().collect()
    }

    #[test]
    fn the_chain_takes_the_first_credential_whose_variables_are_set() {
        let secret = ("AZURE_CLIENT_SECRET", "test-secret");
        let certificate = ("AZURE_CLIENT_CERTIFICATE_PATH", "/etc/azure/app.pfx");
        let token_file = ("AZURE_FEDERATED_TOKEN_FILE", "/var/run/secrets/azure/token");
        let identity_endpoint = ("IDENTITY_ENDPOINT", "http://127.0.0.1:42356/msi/token");

        for (variables, expected) in [
            (
                vec![secret, certificate, token_file, identity_endpoint],
                Source::ClientSecret,
            ),
            (
                vec![certificate, token_file, identity_endpoint],
                Source::ClientCertificate,
            ),
            (
                vec![token_file, identity_endpoint],
                Source::WorkloadIdentity,
            ),
            (vec![identity_endpoint], Source::ManagedIdentity),
            (vec![], Source::DeveloperTools),
        ] {
            let variables = with_principal(&variables);
            assert_eq!(source(&variables).unwrap(), expected, "{variables:?}");
        }
    }

    #[test]
    fn a_service_principal_needs_its_tenant_and_client_id() {
        assert_eq!(
            source(&[
                ("AZURE_CLIENT_ID", "test-client"),
                ("AZURE_CLIENT_SECRET", "test-secret")
            ])
            .unwrap(),
            Source::DeveloperTools
        );
        assert_eq!(
            source(&[
                ("AZURE_TENANT_ID", "test-tenant"),
                ("AZURE_FEDERATED_TOKEN_FILE", "/var/run/secrets/azure/token"),
            ])
            .unwrap(),
            Source::DeveloperTools
        );
    }

    #[test]
    fn azure_token_credentials_narrows_the_chain() {
        let secret = with_principal(&[("AZURE_CLIENT_SECRET", "test-secret")]);
        let narrowed = |value: &'static str, variables: &[(&'static str, &'static str)]| {
            let mut variables = variables.to_vec();
            variables.push(("AZURE_TOKEN_CREDENTIALS", value));
            source(&variables)
        };

        assert_eq!(narrowed("dev", &secret).unwrap(), Source::DeveloperTools);
        assert_eq!(narrowed("prod", &secret).unwrap(), Source::ClientSecret);
        // A virtual machine's managed identity has no variable of its own.
        assert_eq!(narrowed("prod", &[]).unwrap(), Source::ManagedIdentity);
        assert_eq!(
            narrowed("ManagedIdentityCredential", &secret).unwrap(),
            Source::ManagedIdentity
        );
        assert_eq!(
            narrowed("AzureCliCredential", &secret).unwrap(),
            Source::AzureCli
        );
        assert_eq!(
            narrowed("EnvironmentCredential", &secret).unwrap(),
            Source::ClientSecret
        );

        let error = narrowed("WorkloadIdentityCredential", &secret).unwrap_err();
        assert!(
            error.to_string().contains("needs AZURE_TENANT_ID"),
            "{error}"
        );
    }

    #[test]
    fn each_credential_builds_without_fetching_a_token() {
        // The workload identity reads its token file as it's built.
        let token_file =
            std::env::temp_dir().join(format!("laravel-azure-token-{}", std::process::id()));
        std::fs::write(&token_file, "test-federated-token").unwrap();
        let config = read(&with_principal(&[
            ("AZURE_CLIENT_SECRET", "test-secret"),
            ("AZURE_FEDERATED_TOKEN_FILE", token_file.to_str().unwrap()),
        ]));

        // Laravel's HTTP client, as the SDK's own needs the TLS provider an application installs.
        let options = ClientOptions {
            transport: Some(Transport::new(Arc::new(LaravelHttpClient::new()))),
            ..ClientOptions::default()
        };

        for source in [
            Source::ClientSecret,
            Source::WorkloadIdentity,
            Source::ManagedIdentity,
            Source::DeveloperTools,
            Source::AzureCli,
            Source::AzureDeveloperCli,
        ] {
            source
                .credential(&config, options.clone())
                .unwrap_or_else(|error| panic!("{}: {error}", source.name()));
        }
        std::fs::remove_file(token_file).unwrap();
    }

    #[cfg(not(feature = "certificate"))]
    #[test]
    fn a_certificate_needs_the_certificate_feature() {
        let config = read(&with_principal(&[(
            "AZURE_CLIENT_CERTIFICATE_PATH",
            "/etc/azure/app.pfx",
        )]));

        let error = Source::ClientCertificate
            .credential(&config, ClientOptions::default())
            .unwrap_err();
        assert!(
            error.to_string().contains("`certificate` feature"),
            "{error}"
        );
    }
}
