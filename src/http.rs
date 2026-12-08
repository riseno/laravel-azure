use std::time::Duration;

use async_trait::async_trait;
use azure_core::Bytes;
use azure_core::error::{Error, ErrorKind};
use azure_core::http::headers::Headers;
use azure_core::http::{AsyncRawResponse, Body, HttpClient, Request, Transport, Url};
use azure_core::stream::SeekableStream;
use futures::AsyncReadExt;
use laravel::context::Context;
use laravel::http::client::{self, Client, reqwest};
use laravel::stream::TryStreamExt;

/// The Azure SDK's own HTTP client, reqwest with Laravel's TLS provider.
///
/// `AZURE_HTTP_CLIENT=sdk` sends every client's requests with it. To send only one client's, such
/// as Blob Storage's for large uploads, give it to that client's options:
///
/// ```no_run
/// use laravel_azure::azure_core::http::ClientOptions;
/// # fn example(azure: &laravel_azure::Azure) {
///
/// let options = ClientOptions {
///     transport: Some(laravel_azure::sdk_http_client()),
///     ..azure.client_options()
/// };
/// # let _ = options;
/// # }
/// ```
///
/// Its requests stream their bodies, from anywhere, but `client::fake()` doesn't answer them and
/// they have no `http_client` span. Each call returns a client with connections of its own.
pub fn sdk_http_client() -> Transport {
    Transport::new(azure_core::http::new_http_client(None))
}

/// The Azure SDK's HTTP client: it sends each request with Laravel's, so the request is an
/// `http_client` span, and `client::fake()` answers it in tests.
#[derive(Debug)]
pub(crate) struct LaravelHttpClient(Client);

impl LaravelHttpClient {
    pub(crate) fn new() -> Self {
        // Laravel's defaults, but for the timeout, which the SDK's own client gives 60 seconds.
        // Redirects and retries are the SDK's.
        Self(
            Client::new()
                .timeout(Duration::from_secs(60))
                .configure_transport(|transport| {
                    transport
                        .redirect(reqwest::redirect::Policy::none())
                        .retry(reqwest::retry::never())
                }),
        )
    }
}

#[async_trait]
impl HttpClient for LaravelHttpClient {
    async fn execute_request(&self, request: &Request) -> azure_core::Result<AsyncRawResponse> {
        // Laravel's HTTP client finds the application, and its fakes, in the task's context.
        if Context::current().is_none() {
            return Err(Error::with_message(
                ErrorKind::Other,
                "laravel-azure sends Azure requests with Laravel's HTTP client, which works only \
                 inside the application: while it handles a request or runs a command or job, in \
                 `Application::scope`, or in a task spawned with `laravel::task::spawn`",
            ));
        }

        let url = request.url();
        let method = laravel::http::Method::from_bytes(request.method().as_str().as_bytes())
            .map_err(|error| Error::with_error(ErrorKind::Other, error, "invalid HTTP method"))?;
        let mut pending = self.0.request(method, url.as_str());
        let body = match request.body() {
            Body::Bytes(bytes) => bytes.clone(),
            Body::SeekableStream(stream) => read(stream.clone()).await?,
        };
        if !body.is_empty() {
            // The SDK's own content type replaces this one below.
            pending = pending.body(body, "application/octet-stream");
        }
        for (name, value) in request.headers().iter() {
            pending = pending.header(name.as_str(), value.as_str());
        }

        let response = pending
            .stream()
            .await
            .map_err(|error| failed(&error, url))?;
        let mut headers = Headers::new();
        for (name, value) in response.headers() {
            if let Ok(value) = value.to_str() {
                headers.insert(name.as_str().to_owned(), value.to_owned());
            }
        }
        let status = response.status().as_u16().into();
        let url = url.clone();
        let body = response.chunks().map_err(move |error| failed(&error, &url));

        Ok(AsyncRawResponse::new(status, headers, Box::pin(body)))
    }
}

/// The body of a streamed upload, such as a blob read from a file.
// ponytail: read into memory, since Laravel's client sends bytes or a file. Upload large blobs in
// blocks, or with `sdk_http_client`.
async fn read(mut stream: Box<dyn SeekableStream>) -> azure_core::Result<Bytes> {
    stream.reset().await?;
    let mut body = Vec::new();
    stream.read_to_end(&mut body).await.map_err(|error| {
        Error::with_error(ErrorKind::Io, error, "the request body can't be read")
    })?;

    Ok(body.into())
}

/// The SDK's error for a request that failed, which the SDK retries when no response arrived. Its
/// message has the URL without its query string, which may hold a SAS token's signature.
fn failed(error: &client::Error, url: &Url) -> Error {
    let kind = match error {
        client::Error::Connection(_) => ErrorKind::Io,
        _ => ErrorKind::Other,
    };
    let mut redacted = url.clone();
    redacted.set_query(None);

    Error::with_message(
        kind,
        error.to_string().replace(url.as_str(), redacted.as_str()),
    )
}

#[cfg(test)]
mod tests {
    use azure_core::http::{Method, Request};
    use laravel::http::client;
    use laravel::testing::prelude::Application;

    use super::*;

    fn app() -> Application {
        Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .create()
    }

    const SAS: &str =
        "https://test.blob.core.windows.net/invoices?sv=2022-11-02&sig=test-signature";

    #[laravel::test(app = app)]
    async fn a_request_goes_through_laravels_http_client_with_its_headers_and_body() {
        let http = client::fake()
            .with(
                "test.blob.core.windows.net/*",
                client::response().status(201).header("etag", "\"0x1\""),
            )
            .prevent_stray_requests();
        let mut request = Request::new(SAS.parse().unwrap(), Method::Put);
        request.insert_header("x-ms-version", "2026-04-06");
        request.insert_header("content-type", "text/plain");
        request.set_body("hello");

        let response = LaravelHttpClient::new()
            .execute_request(&request)
            .await
            .unwrap();

        assert_eq!(u16::from(response.status()), 201);
        assert_eq!(
            response.headers().get_optional_str(&"etag".into()),
            Some("\"0x1\"")
        );
        http.assert_sent(|request| {
            request.method() == "PUT"
                && request.url() == SAS
                && request.header("x-ms-version") == Some("2026-04-06")
                && request.header("content-type") == Some("text/plain")
                && request.body() == b"hello"
        });
    }

    #[laravel::test(app = app)]
    async fn a_failure_names_the_url_without_its_sas_token() {
        let _http = client::fake().prevent_stray_requests();
        let request = Request::new(SAS.parse().unwrap(), Method::Get);

        let error = LaravelHttpClient::new()
            .execute_request(&request)
            .await
            .unwrap_err()
            .to_string();

        assert!(
            error.contains("https://test.blob.core.windows.net/invoices"),
            "{error}"
        );
        assert!(!error.contains("test-signature"), "{error}");
    }

    #[laravel::test]
    async fn outside_the_application_a_request_fails_instead_of_panicking() {
        let _app = app();
        let request = Request::new(SAS.parse().unwrap(), Method::Get);

        let error = LaravelHttpClient::new()
            .execute_request(&request)
            .await
            .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("works only inside the application"),
            "{error}"
        );
    }
}
