use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use azure_core::credentials::Secret;
use azure_core::hmac::hmac_sha256;
use azure_core::http::policies::{Policy, PolicyResult};
use azure_core::http::{Context, Request};
use azure_core::time::{OffsetDateTime, to_rfc7231};

/// Signs each try of a Blob or Queue request with the storage account's key, as Shared Key
/// authorization, which the SDK leaves to the application. Microsoft's tools sign Azurite's
/// requests this way.
#[derive(Debug)]
pub(crate) struct SharedKeyPolicy {
    account: String,
    key: Secret,
}

impl SharedKeyPolicy {
    pub(crate) fn new(account: String, key: Secret) -> Arc<Self> {
        Arc::new(Self { account, key })
    }
}

#[async_trait]
impl Policy for SharedKeyPolicy {
    async fn send(
        &self,
        ctx: &Context,
        request: &mut Request,
        next: &[Arc<dyn Policy>],
    ) -> PolicyResult {
        request.insert_header("x-ms-date", to_rfc7231(&OffsetDateTime::now_utc()));
        let signature = hmac_sha256(&string_to_sign(&self.account, request), &self.key)?;
        request.insert_header(
            "authorization",
            format!("SharedKey {}:{signature}", self.account),
        );

        next[0].send(ctx, request, &next[1..]).await
    }
}

/// What Shared Key signs, as Microsoft documents it for Blob and Queue requests: the method, the
/// standard headers, the `x-ms-` headers, and the account's path with the query parameters.
fn string_to_sign(account: &str, request: &Request) -> String {
    let headers = request.headers();
    let header = |name: &'static str| headers.get_optional_str(&name.into()).unwrap_or_default();
    // Since version 2015-02-21, an empty body's length is empty. Without the header, the
    // transport sends the body's length.
    let length = match (header("content-length"), request.body().len()) {
        ("", Some(length)) if length > 0 => length.to_string(),
        ("0", _) => String::new(),
        (length, _) => length.to_owned(),
    };

    let mut signed = [
        request.method().as_str(),
        header("content-encoding"),
        header("content-language"),
        &length,
        header("content-md5"),
        header("content-type"),
        // The date is in `x-ms-date`.
        "",
        header("if-modified-since"),
        header("if-match"),
        header("if-none-match"),
        header("if-unmodified-since"),
        header("range"),
    ]
    .join("\n");
    signed.push('\n');

    let mut ms_headers: Vec<_> = headers
        .iter()
        .filter(|(name, _)| name.as_str().starts_with("x-ms-"))
        .map(|(name, value)| {
            let value = value.as_str().split_whitespace().collect::<Vec<_>>();
            format!("{}:{}\n", name.as_str(), value.join(" "))
        })
        .collect();
    ms_headers.sort();
    signed.extend(ms_headers);

    let url = request.url();
    signed.push_str(&format!("/{account}{}", url.path()));
    let mut parameters = BTreeMap::<_, Vec<_>>::new();
    for (name, value) in url.query_pairs() {
        parameters
            .entry(name.to_lowercase())
            .or_default()
            .push(value.into_owned());
    }
    for (name, mut values) in parameters {
        values.sort();
        signed.push_str(&format!("\n{name}:{}", values.join(",")));
    }

    signed
}

#[cfg(test)]
mod tests {
    use azure_core::http::Method;

    use super::*;

    #[test]
    fn the_string_to_sign_holds_the_headers_and_the_canonical_resource() {
        let url = "http://127.0.0.1:10000/devstoreaccount1/invoices?restype=container&comp=list&include=metadata";
        let mut request = Request::new(url.parse().unwrap(), Method::Get);
        request.insert_header("x-ms-version", "2026-04-06");
        request.insert_header("x-ms-date", "Mon, 07 Dec 2026 10:00:00 GMT");
        request.insert_header("x-ms-meta-owner", "  billing   team ");
        request.insert_header("content-length", "0");

        assert_eq!(
            string_to_sign("devstoreaccount1", &request),
            "GET\n\n\n\n\n\n\n\n\n\n\n\n\
             x-ms-date:Mon, 07 Dec 2026 10:00:00 GMT\n\
             x-ms-meta-owner:billing team\n\
             x-ms-version:2026-04-06\n\
             /devstoreaccount1/devstoreaccount1/invoices\n\
             comp:list\n\
             include:metadata\n\
             restype:container"
        );
    }

    #[test]
    fn a_body_without_a_length_header_signs_its_length() {
        let url = "https://invoices.queue.core.windows.net/orders/messages";
        let mut request = Request::new(url.parse().unwrap(), Method::Post);
        request.insert_header("content-type", "application/xml");
        request.set_body("<QueueMessage/>");

        assert!(
            string_to_sign("invoices", &request).starts_with(
                "POST\n\n\n15\n\napplication/xml\n\n\n\n\n\n\n/invoices/orders/messages"
            ),
            "{}",
            string_to_sign("invoices", &request)
        );
    }
}
