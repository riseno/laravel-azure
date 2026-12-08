use laravel::Error;
use laravel::console::{Console, command};
use laravel::container::Inject;
use serde_json::Value;

use crate::Azure;

/// The scope of Azure Resource Manager, which every principal can get a token for.
const SCOPE: &str = "https://management.azure.com/.default";

/// Print the Azure tenant and the principal that the application's credentials belong to
#[command("azure:whoami")]
pub async fn whoami(console: &mut Console, azure: Inject<Azure>) -> u8 {
    match claims(&azure).await {
        Ok(claims) => {
            let claim = |name: &str| claims.get(name).and_then(Value::as_str);
            // A user's token names the user. An application's, a service principal's or a managed
            // identity's, names the application.
            let principal = ["upn", "unique_name", "preferred_username"]
                .into_iter()
                .find_map(claim)
                .map(str::to_owned)
                .or_else(|| claim("appid").map(|app| format!("application {app}")));

            console.line(format!("Tenant: {}", claim("tid").unwrap_or("unknown")));
            console.line(format!(
                "Principal: {}",
                principal.as_deref().unwrap_or("unknown")
            ));
            console.line(format!("Object ID: {}", claim("oid").unwrap_or("unknown")));
            console.line(format!("Credential: {}", azure.credential_name()));
            0
        }
        Err(error) => {
            console.error(format!(
                "The Azure credentials couldn't be checked: {error}"
            ));
            1
        }
    }
}

/// The claims of a token for Azure Resource Manager. Only Entra ID can verify a token's signature,
/// so the claims are read as they are, and the token goes nowhere.
async fn claims(azure: &Azure) -> laravel::Result<Value> {
    let token = azure.credential().get_token(&[SCOPE], None).await?;
    let payload = token
        .token
        .secret()
        .split('.')
        .nth(1)
        .ok_or_else(|| Error::msg("the access token isn't a JWT"))?;
    let json = azure_core::base64::decode_url_safe(payload)?;

    Ok(serde_json::from_slice(&json)?)
}
