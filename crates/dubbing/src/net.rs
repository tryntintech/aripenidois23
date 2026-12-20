//! Fetching pages and searching titles over HTTPS (feature `net`).

use std::io::Read;

use crate::wiki::{Page, WikiError, page_from_json, parse_link, parse_url, search_url, titles_from_json};

/// The most an answer may weigh: a large wiki page is well under 2 MB.
const MAX_ANSWER: u64 = 16 * 1024 * 1024;

fn agent() -> ureq::Agent {
    let provider = std::sync::Arc::new(rustls_rustcrypto::provider());
    ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::Rustls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .unversioned_rustls_crypto_provider(provider)
                .build(),
        )
        .timeout_connect(Some(std::time::Duration::from_secs(20)))
        .timeout_per_read(Some(std::time::Duration::from_secs(30)))
        .user_agent("FilmCraft (dubbing credits)")
        .build()
        .into()
}

/// The body at `url`, as text.
pub fn get_text(url: &str) -> Result<String, WikiError> {
    let mut answer = agent().get(url).call().map_err(|e| WikiError::Network(e.to_string()))?;
    let mut body = String::new();
    answer.body_mut().as_reader().take(MAX_ANSWER).read_to_string(&mut body).map_err(|e| WikiError::Network(e.to_string()))?;
    Ok(body)
}

/// The bytes at `url` (a voice sample, a picture), at most `max` bytes.
pub fn get_bytes(url: &str, max: u64) -> Result<Vec<u8>, WikiError> {
    let mut answer = agent().get(url).call().map_err(|e| WikiError::Network(e.to_string()))?;
    let mut body = Vec::new();
    answer.body_mut().as_reader().take(max).read_to_end(&mut body).map_err(|e| WikiError::Network(e.to_string()))?;
    Ok(body)
}

/// The page a link or title names.
pub fn fetch(link: &str) -> Result<Page, WikiError> {
    let (host, title) = parse_link(link)?;
    page_from_json(&host, &get_text(&parse_url(&host, &title))?)
}

/// Titles on `host` that match `query`.
pub fn search(host: &str, query: &str) -> Result<Vec<String>, WikiError> {
    Ok(titles_from_json(&get_text(&search_url(host, query, 10))?))
}

/// The direct address of a wiki file (`Arquivo:Voz.ogg`), through the wiki's own redirect.
pub fn file_url(host: &str, file: &str) -> String {
    format!("https://{host}/wiki/Special:FilePath/{}", crate::text::percent_encode(&file.replace(' ', "_")))
}
