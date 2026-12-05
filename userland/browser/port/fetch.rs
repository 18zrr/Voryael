//! Bounded guest HTTP(S) fetch shared by the download worker and TLS probe.
use bytes::Bytes;
use http_body_util::{BodyExt, Empty, Limited};
use hyper_rustls::HttpsConnectorBuilder;
use hyper_util::{client::legacy::Client, rt::TokioExecutor};
use std::{error::Error, sync::Arc};
use url::Url;

pub type FetchError = Box<dyn Error + Send + Sync>;

pub async fn get(mut url: Url, extra_root: &[u8]) -> Result<Vec<u8>, FetchError> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let verifier = if extra_root.is_empty() {
        rustls_platform_verifier::Verifier::new(provider.clone())?
    } else {
        rustls_platform_verifier::Verifier::new_with_extra_roots([extra_root.to_vec().into()], provider.clone())?
    };
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous().with_custom_certificate_verifier(Arc::new(verifier)).with_no_client_auth();
    let connector = HttpsConnectorBuilder::new().with_tls_config(config).https_or_http().enable_http1().build();
    let client = Client::builder(TokioExecutor::new()).build::<_, Empty<Bytes>>(connector);
    for _ in 0..8 {
        if !matches!(url.scheme(), "http" | "https") { return Err("unsupported download URL".into()); }
        url.set_fragment(None);
        let response = client.get(url.as_str().parse()?).await?;
        if response.status().is_redirection() {
            let location = response.headers().get("location").ok_or("redirect missing Location")?;
            let next = url.join(location.to_str()?)?;
            if url.scheme() == "https" && next.scheme() == "http" { return Err("insecure redirect".into()); }
            url = next;
            continue;
        }
        if !response.status().is_success() { return Err(format!("HTTP {}", response.status()).into()); }
        let body = Limited::new(response.into_body(), 512 * 1024).collect().await?;
        return Ok(body.to_bytes().to_vec());
    }
    Err("too many redirects".into())
}
