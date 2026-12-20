//! Voice samples a cell links to: `<audio>` sources, file links (`.ogg`, `.mp3`…), wiki file pages
//! and the `data-*` attributes of the wiki's audio player.

use std::sync::LazyLock;

use regex::Regex;
use scraper::ElementRef;
use serde::{Deserialize, Serialize};

use crate::text::percent_decode;

/// A voice sample: a direct URL, or a wiki file title the wiki resolves to one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audio {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

static EXT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)\.(ogg|oga|mp3|wav|m4a|opus|flac|webm)($|[/?#])").ok());
static EMBEDDED: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r#"(?i)(?:https?:)?//[^"'\s<>()]+?\.(?:ogg|oga|mp3|wav|m4a|opus|flac|webm)(?:/revision/latest[^"'\s<>()]*)?"#).ok());
static FILE_PAGE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?i)^https?://[^/]*(wikia|fandom)[^/]*/.*/(wiki/)?(arquivo|file|ficheiro|media|especial:filepath)[:/]").ok());
static NS_PREFIX: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)^.*?(arquivo|file|ficheiro|media|especial:filepath)[:/]").ok());

fn is_audio(v: &str) -> bool {
    EXT.as_ref().is_some_and(|r| r.is_match(v))
}

fn file_title(v: &str) -> String {
    let v = v.rsplit_once("/wiki/").map_or(v, |(_, t)| t);
    let v = NS_PREFIX.as_ref().map_or(v.to_string(), |r| r.replace(v, "").into_owned());
    let v = v.split(['?', '#']).next().unwrap_or(&v).to_string();
    percent_decode(&v).replace('_', " ")
}

struct Found {
    key: String,
    audio: Audio,
}

fn add(out: &mut Vec<Found>, raw: &str, is_title: bool) {
    if !is_audio(raw) {
        return;
    }
    let mut v = raw.trim().replace("&amp;", "&");
    if let Some(rest) = v.strip_prefix("//") {
        v = format!("https://{rest}");
    }
    let audio = if FILE_PAGE.as_ref().is_some_and(|r| r.is_match(&v)) || v.starts_with("/wiki/") || is_title {
        Audio { url: None, file: Some(file_title(&v)) }
    } else if v.starts_with("http://") || v.starts_with("https://") {
        Audio { url: Some(v.clone()), file: None }
    } else {
        Audio { url: None, file: Some(file_title(&v)) }
    };
    let id = audio.url.clone().or_else(|| audio.file.clone()).unwrap_or_default();
    let id = id.split("/revision").next().unwrap_or(&id);
    let key = id.rsplit('/').next().unwrap_or(id).to_lowercase().replace(' ', "_");
    match out.iter_mut().find(|f| f.key == key) {
        None => out.push(Found { key, audio }),
        // a direct URL is better than a file name
        Some(old) if audio.url.is_some() && old.audio.url.is_none() => old.audio = audio,
        Some(_) => {}
    }
}

/// The voice samples in `el`, in page order, each once.
pub fn audios_in(el: ElementRef<'_>) -> Vec<Audio> {
    let mut out = Vec::new();
    let nodes = std::iter::once(el).chain(el.descendants().filter_map(ElementRef::wrap).skip(1));
    for n in nodes {
        for (name, value) in n.value().attrs() {
            if !is_audio(value) {
                continue;
            }
            // a URL inside JSON or player configuration
            if let Some(m) = EMBEDDED.as_ref().and_then(|r| r.find(value))
                && m.as_str() != value.trim()
            {
                add(&mut out, m.as_str(), false);
                continue;
            }
            let looks_url = value.trim().starts_with("//") || value.trim().starts_with("http") || value.trim().starts_with("/wiki/");
            if matches!(name, "data-mwtitle" | "data-file" | "data-filename" | "data-image-name" | "data-title" | "data-name" | "alt" | "title") && !looks_url {
                add(&mut out, value, true);
            } else if looks_url {
                add(&mut out, value, false);
            } else if name.starts_with("data-") {
                add(&mut out, value, !value.contains('/'));
            }
        }
    }
    // last resort: audio URLs written anywhere in the markup (a player's script)
    if out.is_empty()
        && let Some(r) = EMBEDDED.as_ref()
    {
        let html = el.inner_html();
        for m in r.find_iter(&html) {
            add(&mut out, m.as_str(), false);
        }
    }
    out.into_iter().map(|f| f.audio).collect()
}
