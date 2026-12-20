//! A voice index built from a dubbing wiki's own demos: every page in its voice actors' category
//! that holds audio files (the demos the wiki keeps of each actor) gives that actor one print, the
//! centre of the voiced windows of their demos.
//!
//! [`voice_pages`] lists the pages and their audio files through the MediaWiki API, [`file_urls`]
//! resolves the files, and [`actor_print`] turns decoded demos into the print. The engine's
//! `dubbing.buildIndex` runs them as a job and saves as it goes, so a long first build can stop
//! and carry on.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::ecapa::Ecapa;
use crate::voice::{self, Actor, Fbank};
use crate::wiki::WikiError;

/// The wiki category that lists voice actors.
pub const CATEGORY: &str = "Categoria:Dubladores";
/// Audio files larger than this are skipped (demos are a few megabytes).
pub const MAX_FILE_BYTES: u64 = 25 * 1024 * 1024;
/// At most this many windows (2 minutes of speech) make one actor's print.
pub const MAX_WINDOWS: usize = 80;
/// An actor's print needs at least this many windows (6 s of speech).
pub const MIN_WINDOWS: usize = 4;
const AUDIO: [&str; 6] = [".mp3", ".ogg", ".oga", ".wav", ".flac", ".opus"];

/// A voice actor's page and the audio files it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoicePage {
    pub title: String,
    pub files: Vec<String>,
}

impl VoicePage {
    /// The actor's name: the page title without a trailing "(…)" qualifier.
    pub fn actor(&self) -> String {
        let t = self.title.trim();
        match t.rfind(" (") {
            Some(i) if t.ends_with(')') && i > 0 => t[..i].trim().to_string(),
            _ => t.to_string(),
        }
    }
}

fn is_audio(file: &str) -> bool {
    let f = file.to_lowercase();
    AUDIO.iter().any(|e| f.ends_with(e))
}

fn api(host: &str, query: &str) -> String {
    format!("https://{host}/api.php?action=query&format=json&formatversion=2&{query}")
}

/// One answer of the category listing: each page's audio files, and the continuation to send back.
pub fn pages_from_json(json: &str, into: &mut BTreeMap<String, Vec<String>>) -> Result<Option<Vec<(String, String)>>, WikiError> {
    let v: Value = serde_json::from_str(json).map_err(|_| WikiError::BadAnswer)?;
    for p in v.pointer("/query/pages").and_then(Value::as_array).into_iter().flatten() {
        let Some(title) = p.get("title").and_then(Value::as_str) else { continue };
        let files = into.entry(title.to_string()).or_default();
        for i in p.get("images").and_then(Value::as_array).into_iter().flatten() {
            if let Some(f) = i.get("title").and_then(Value::as_str).filter(|f| is_audio(f))
                && !files.iter().any(|x| x == f)
            {
                files.push(f.to_string());
            }
        }
    }
    Ok(v.get("continue").and_then(Value::as_object).map(|c| c.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()))
}

/// Every page of [`CATEGORY`] with audio files, in title order. `stop` ends the listing early.
pub fn voice_pages(host: &str, stop: &dyn Fn() -> bool) -> Result<Vec<VoicePage>, WikiError> {
    let base = format!("generator=categorymembers&gcmtitle={}&gcmtype=page&gcmlimit=100&prop=images&imlimit=max", crate::text::percent_encode(CATEGORY));
    let mut pages = BTreeMap::new();
    let mut cont: Vec<(String, String)> = Vec::new();
    // a few thousand pages are a few hundred answers; the cap only stops a wiki that never ends
    for _ in 0..2000 {
        if stop() {
            break;
        }
        let extra: String = cont.iter().map(|(k, v)| format!("&{k}={}", crate::text::percent_encode(v))).collect();
        match pages_from_json(&crate::net::get_text(&api(host, &format!("{base}{extra}")))?, &mut pages)? {
            Some(c) => cont = c,
            None => break,
        }
    }
    Ok(pages.into_iter().filter(|(_, f)| !f.is_empty()).map(|(title, files)| VoicePage { title, files }).collect())
}

/// The download address and size of each file (up to 50 at a time, as the API takes them).
pub fn file_urls(host: &str, files: &[String]) -> Result<Vec<(String, u64)>, WikiError> {
    let mut out = Vec::new();
    for chunk in files.chunks(50) {
        let titles = chunk.iter().map(|f| crate::text::percent_encode(f)).collect::<Vec<_>>().join("|");
        let v: Value = serde_json::from_str(&crate::net::get_text(&api(host, &format!("prop=imageinfo&iiprop=url|size&titles={titles}")))?)
            .map_err(|_| WikiError::BadAnswer)?;
        for p in v.pointer("/query/pages").and_then(Value::as_array).into_iter().flatten() {
            let info = p.pointer("/imageinfo/0");
            if let (Some(url), Some(size)) = (info.and_then(|i| i.get("url")).and_then(Value::as_str), info.and_then(|i| i.get("size")).and_then(Value::as_u64))
            {
                out.push((url.to_string(), size));
            }
        }
    }
    Ok(out)
}

/// The extension of a wiki file address (`…/Demo.ogg/revision/latest?cb=…` gives "ogg").
pub fn extension(url: &str) -> String {
    let path = url.split('?').next().unwrap_or(url);
    let path = path.split("/revision/").next().unwrap_or(path);
    path.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// The demos of `page`, decoded to mono 16 kHz; files that fail to download or decode are left
/// out and counted.
pub fn demos(host: &str, page: &VoicePage, stop: &dyn Fn() -> bool) -> Result<(Vec<Vec<f32>>, usize), WikiError> {
    let mut out = Vec::new();
    let mut failed = 0;
    for (url, size) in file_urls(host, &page.files)? {
        if stop() {
            break;
        }
        if size > MAX_FILE_BYTES {
            failed += 1;
            continue;
        }
        match crate::net::get_bytes(&url, MAX_FILE_BYTES)
            .map_err(|e| e.to_string())
            .and_then(|b| crate::decode::decode_16k(b, &extension(&url)).map_err(|e| e.to_string()))
        {
            Ok(pcm) => out.push(pcm),
            Err(_) => failed += 1,
        }
    }
    Ok((out, failed))
}

/// The print of an actor from their demos (mono 16 kHz each): the centre of up to [`MAX_WINDOWS`]
/// voiced windows taken evenly across the demos, and the seconds of speech behind it; `None`
/// with fewer than [`MIN_WINDOWS`].
pub fn actor_print(model: &Ecapa, fbank: &Fbank, demos: &[Vec<f32>], stop: &dyn Fn() -> bool) -> Result<Option<(Vec<f32>, f32)>, crate::ecapa::EcapaError> {
    let windows: Vec<(usize, usize)> = demos.iter().enumerate().flat_map(|(d, pcm)| voice::windows(pcm).into_iter().map(move |a| (d, a))).collect();
    if windows.len() < MIN_WINDOWS {
        return Ok(None);
    }
    let step = windows.len().div_ceil(MAX_WINDOWS);
    let mut acc = vec![0.0f32; voice::DIM];
    let mut n = 0usize;
    for &(d, a) in windows.iter().step_by(step) {
        if stop() {
            return Ok(None);
        }
        let Some(w) = demos.get(d).and_then(|pcm| pcm.get(a..a + voice::WINDOW)) else { continue };
        model.embed(&fbank.features(w))?.iter().zip(&mut acc).for_each(|(e, s)| *s += e);
        n += 1;
    }
    Ok((n >= MIN_WINDOWS).then(|| (voice::normalize(acc), n as f32 * 1.5)))
}

/// An index entry for `page` with its print.
pub fn actor(page: &VoicePage, print: Vec<f32>, seconds: f32) -> Actor {
    Actor { name: page.actor(), works: Vec::new(), fandom: true, seconds, v: print.iter().map(|x| (x * 1e4).round() / 1e4).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_keeps_audio_files_and_the_continuation() {
        let json = r#"{"continue":{"imcontinue":"12|X.png","continue":"||"},"query":{"pages":[
            {"pageid":1,"title":"Abner Debret","images":[{"title":"Arquivo:Bzer.mp3"},{"title":"Arquivo:Brasil.png"}]},
            {"pageid":2,"title":"Ana (dubladora)","images":[{"title":"Arquivo:Demo.OGG"}]},
            {"pageid":3,"title":"Sem Demo"}]}}"#;
        let mut pages = BTreeMap::new();
        let cont = pages_from_json(json, &mut pages).unwrap().unwrap();
        assert!(cont.contains(&("imcontinue".to_string(), "12|X.png".to_string())));
        assert_eq!(pages["Abner Debret"], vec!["Arquivo:Bzer.mp3"]);
        assert_eq!(pages["Ana (dubladora)"], vec!["Arquivo:Demo.OGG"]);
        assert!(pages["Sem Demo"].is_empty());
        assert_eq!(extension("https://x/images/f/fc/Os_Smurfs_(1%C2%AA).ogg/revision/latest?cb=2025&path-prefix=pt-br"), "ogg");
        assert_eq!(extension("https://x/a/Bzer.MP3"), "mp3");
        let p = VoicePage { title: "Ana (dubladora)".into(), files: vec![] };
        assert_eq!(p.actor(), "Ana");
        assert!(pages_from_json(r#"{"query":{"pages":[]}}"#, &mut pages).unwrap().is_none());
    }
}
