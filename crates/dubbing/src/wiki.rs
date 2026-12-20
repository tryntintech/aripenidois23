//! The wiki side: a page link into host and title, the API addresses, and the API's answers.

use serde_json::Value;

use crate::extract::{Credits, extract};
use crate::text::{clean, percent_decode, percent_encode};

/// The Dublagem Wiki, the default site.
pub const DEFAULT_HOST: &str = "dublagem.fandom.com";

/// Why a page could not be read.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WikiError {
    #[error("the link is not a wiki page (…/wiki/Page_Name)")]
    NotAPage,
    #[error("the wiki answered: {0}")]
    Wiki(String),
    #[error("the wiki's answer could not be read")]
    BadAnswer,
    #[error("network: {0}")]
    Network(String),
}

/// A page as the wiki's `parse` API returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub host: String,
    pub title: String,
    pub html: String,
    pub categories: Vec<String>,
}

impl Page {
    /// The page read into credits.
    pub fn credits(&self) -> Credits {
        extract(&self.title, &self.html, &self.categories)
    }

    /// The page's address.
    pub fn url(&self) -> String {
        format!("https://{}/wiki/{}", self.host, percent_encode(&self.title.replace(' ', "_")).replace("%3A", ":"))
    }
}

/// The host and title a link or a typed title names: a full page link (`https://host/wiki/Title`
/// or `…/index.php?title=Title`), or a bare title on [`DEFAULT_HOST`].
pub fn parse_link(link: &str) -> Result<(String, String), WikiError> {
    let link = link.trim();
    let Some(rest) = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://")) else {
        // a typed title
        let t = clean(link);
        return if t.is_empty() { Err(WikiError::NotAPage) } else { Ok((DEFAULT_HOST.to_string(), t)) };
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
        return Err(WikiError::NotAPage);
    }
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let title = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("title="))
        .map(str::to_string)
        .or_else(|| path.split_once("wiki/").map(|(_, t)| t.split('#').next().unwrap_or(t).to_string()))
        .ok_or(WikiError::NotAPage)?;
    let title = clean(&percent_decode(&title.replace('+', " ")).replace('_', " "));
    if title.is_empty() { Err(WikiError::NotAPage) } else { Ok((host.to_lowercase(), title)) }
}

/// The API address that returns `title`'s HTML and categories.
pub fn parse_url(host: &str, title: &str) -> String {
    format!(
        "https://{host}/api.php?action=parse&format=json&formatversion=2&redirects=1&prop=text%7Cdisplaytitle%7Ccategories&page={}",
        percent_encode(title)
    )
}

/// The API address that suggests titles for `query`.
pub fn search_url(host: &str, query: &str, limit: u32) -> String {
    format!("https://{host}/api.php?action=opensearch&format=json&namespace=0&limit={}&search={}", limit.clamp(1, 50), percent_encode(query))
}

/// Strips tags from the API's `displaytitle` (it may carry `<i>` and `<span>`).
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    clean(&out.replace("&amp;", "&").replace("&#39;", "'").replace("&quot;", "\""))
}

/// Reads the `parse` API's answer.
pub fn page_from_json(host: &str, json: &str) -> Result<Page, WikiError> {
    let v: Value = serde_json::from_str(json).map_err(|_| WikiError::BadAnswer)?;
    if let Some(e) = v.get("error") {
        return Err(WikiError::Wiki(e.get("info").and_then(Value::as_str).unwrap_or("page not found").to_string()));
    }
    let p = v.get("parse").ok_or(WikiError::BadAnswer)?;
    let html = p.get("text").and_then(|t| t.as_str().or_else(|| t.get("*").and_then(Value::as_str))).ok_or(WikiError::BadAnswer)?;
    let raw_title = p.get("title").and_then(Value::as_str).unwrap_or_default();
    let display = p.get("displaytitle").and_then(Value::as_str).map(strip_tags).filter(|t| !t.is_empty());
    let categories = p
        .get("categories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.get("category").or_else(|| c.get("*")).and_then(Value::as_str))
        .map(|c| c.replace('_', " "))
        .collect();
    Ok(Page { host: host.to_string(), title: display.unwrap_or_else(|| raw_title.to_string()), html: html.to_string(), categories })
}

/// Reads the `opensearch` API's answer: the suggested titles.
pub fn titles_from_json(json: &str) -> Vec<String> {
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| v.get(1).and_then(Value::as_array).cloned())
        .into_iter()
        .flatten()
        .filter_map(|t| t.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_titles_name_a_page() {
        assert_eq!(
            parse_link("https://dublagem.fandom.com/wiki/Taxi_Driver:_Motorista_de_T%C3%A1xi").unwrap(),
            ("dublagem.fandom.com".into(), "Taxi Driver: Motorista de Táxi".into())
        );
        assert_eq!(parse_link("https://dublagem.fandom.com/index.php?title=Ponyo&action=edit").unwrap().1, "Ponyo");
        assert_eq!(parse_link("O Serviço de Entregas da Kiki").unwrap(), (DEFAULT_HOST.into(), "O Serviço de Entregas da Kiki".into()));
        assert_eq!(parse_link("https://example.com/"), Err(WikiError::NotAPage));
        assert_eq!(parse_link("  "), Err(WikiError::NotAPage));
    }
}
