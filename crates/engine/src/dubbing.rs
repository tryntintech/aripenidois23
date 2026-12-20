//! Dubbing credits in the sequence: a dubbing wiki's page (`filmcraft-dubbing`) read into its
//! dubs and cast, then placed as captions or markers, one per role, each saying who voices whom
//! and in which dub ("Kiki — Flávia Saddy", "1ª DUBLAGEM - DOUBLE SOUND (1997)").
//!
//! `dubbing.credits` fetches a page (desktop builds with the `dubbing-net` feature); the placing
//! commands take either a link (fetched the same way) or credits already fetched, so the panel can
//! fetch in the background and an agent can edit the credits before placing them.

use filmcraft_dubbing::{Credits, Dub, Role};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, str_p};
use crate::{Result, Session};

/// The most roles one call places, so a huge page can't flood the sequence.
const MAX_ROLES: usize = 500;

/// The credits a command names: `credits` (as `dubbing.credits` returned them) or a `link`.
pub(crate) fn credits_p(p: &Value, cmd: &str) -> Result<Credits> {
    if let Some(c) = p.get("credits").filter(|v| !v.is_null()) {
        return serde_json::from_value(c.clone()).map_err(|e| bad(cmd, format!("`credits` is not what dubbing.credits returns: {e}")));
    }
    let link = str_p(p, "link").ok_or_else(|| bad(cmd, "need `link` (a wiki page link or title) or `credits`"))?;
    fetch(link, cmd)
}

#[cfg(feature = "dubbing-net")]
fn fetch(link: &str, cmd: &str) -> Result<Credits> {
    filmcraft_dubbing::net::fetch(link).map(|page| page.credits()).map_err(|e| bad(cmd, e.to_string()))
}

#[cfg(not(feature = "dubbing-net"))]
fn fetch(_link: &str, cmd: &str) -> Result<Credits> {
    Err(bad(cmd, "this build can't fetch wiki pages; pass `credits` instead"))
}

/// The dubs a command names: `dub` (its number) or every dub.
pub(crate) fn dubs_p<'a>(credits: &'a Credits, p: &Value, cmd: &str) -> Result<Vec<&'a Dub>> {
    match p.get("dub").and_then(Value::as_u64) {
        None => Ok(credits.dubs.iter().collect()),
        Some(n) => credits.dubs.iter().find(|d| u64::from(d.number) == n).map(|d| vec![d]).ok_or_else(|| {
            let have: Vec<String> = credits.dubs.iter().map(|d| d.number.to_string()).collect();
            bad(cmd, format!("no dub {n}; this page has dubs {}", have.join(", ")))
        }),
    }
}

/// "Kiki — Flávia Saddy" (voices joined with " / ").
pub fn role_line(role: &Role) -> String {
    let voices: Vec<&str> = role.voices.iter().map(|v| v.name.as_str()).collect();
    format!("{} — {}", role.character, voices.join(" / "))
}

/// The roles to place, in order, with their dub's caption; roles whose voice isn't known yet
/// are left out unless `unknown` is true.
fn roles<'a>(credits: &'a Credits, p: &Value, cmd: &str) -> Result<Vec<(&'a Role, String)>> {
    let with_unknown = p.get("unknown").and_then(Value::as_bool).unwrap_or(false);
    let only = str_p(p, "character").map(filmcraft_dubbing::text::norm);
    let total = credits.dubs.len();
    let mut out = Vec::new();
    for d in dubs_p(credits, p, cmd)? {
        for r in &d.cast {
            if (r.unknown && !with_unknown) || only.as_ref().is_some_and(|o| filmcraft_dubbing::text::norm(&r.character) != *o) {
                continue;
            }
            out.push((r, d.caption(total)));
        }
    }
    if out.is_empty() {
        return Err(bad(cmd, "no roles to place (check `dub` and `character`)"));
    }
    out.truncate(MAX_ROLES);
    Ok(out)
}

fn seconds_p(p: &Value, key: &str, default: f64, cmd: &str) -> Result<f64> {
    match p.get(key).filter(|v| !v.is_null()) {
        None => Ok(default),
        Some(v) => {
            v.as_f64().filter(|x| x.is_finite() && *x >= 0.0 && *x <= 86_400.0).ok_or_else(|| bad(cmd, format!("`{key}` must be seconds from 0 to 86400")))
        }
    }
}

/// `dubbing.credits {link}`: the page's dubs and cast.
fn credits_cmd(_s: &mut Session, p: &Value) -> Result<Value> {
    let c = credits_p(p, "dubbing.credits")?;
    let captions: Vec<String> = c.dubs.iter().map(|d| d.caption(c.dubs.len())).collect();
    Ok(json!({"credits": c, "captions": captions}))
}

/// `dubbing.addCaptions {link|credits, dub?, character?, start?, each?, unknown?}`: one caption per
/// role, `each` seconds long, one after another from `start` (the playhead by default).
fn add_captions(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "dubbing.addCaptions";
    let credits = credits_p(p, CMD)?;
    let list = roles(&credits, p, CMD)?;
    let start = seconds_p(p, "start", s.playhead().seconds(), CMD)?;
    let each = seconds_p(p, "each", 3.0, CMD)?.max(0.5);
    let n = list.len();
    s.one_undo_step_or_none("Add Dubbing Credits", |s| {
        for (i, (role, caption)) in list.iter().enumerate() {
            let text = format!("{}\n{caption}", role_line(role));
            s.execute("captions.add", json!({"seconds": start + i as f64 * each, "durationSeconds": each, "text": text}))?;
        }
        Ok(())
    })?;
    Ok(json!({"added": n, "start": start, "each": each, "title": credits.title}))
}

/// `dubbing.addMarkers {link|credits, dub?, character?, start?, each?, unknown?}`: one marker per
/// role, named "Character — Voice", with the dub's caption and the samples as its comment.
fn add_markers(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "dubbing.addMarkers";
    let credits = credits_p(p, CMD)?;
    let list = roles(&credits, p, CMD)?;
    let start = seconds_p(p, "start", s.playhead().seconds(), CMD)?;
    let each = seconds_p(p, "each", 3.0, CMD)?;
    let n = list.len();
    s.one_undo_step_or_none("Add Dubbing Markers", |s| {
        for (i, (role, caption)) in list.iter().enumerate() {
            let samples: Vec<String> = role.audios.iter().filter_map(|a| a.url.clone().or_else(|| a.file.clone())).collect();
            let comment = if samples.is_empty() { caption.clone() } else { format!("{caption}\n{}", samples.join("\n")) };
            s.execute("markers.add", json!({"seconds": start + i as f64 * each, "name": role_line(role), "comment": comment}))?;
        }
        Ok(())
    })?;
    Ok(json!({"added": n, "start": start, "title": credits.title}))
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    let spec = |id, label, params, run| CommandSpec {
        id,
        label,
        menu: &[],
        shortcut: None,
        params,
        enabled: always,
        run,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        CommandSpec { journal: false, ..spec("dubbing.credits", "Get Dubbing Credits", r#"{"link":str}"#, credits_cmd) },
        spec(
            "dubbing.addCaptions",
            "Add Dubbing Credits as Captions",
            r#"{"link":str?,"credits":obj?,"dub":n?,"character":str?,"start":seconds?,"each":seconds?,"unknown":bool?}"#,
            add_captions,
        ),
        spec(
            "dubbing.addMarkers",
            "Add Dubbing Credits as Markers",
            r#"{"link":str?,"credits":obj?,"dub":n?,"character":str?,"start":seconds?,"each":seconds?,"unknown":bool?}"#,
            add_markers,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::Session;

    /// A small page's credits, as `dubbing.credits` returns them.
    fn credits() -> serde_json::Value {
        json!({"title": "Obra", "categories": [], "dubs": [
            {"number": 1, "name": "Álamo", "studio": "Álamo", "directors": [], "place": [], "year": "", "cast": [
                {"character": "Ponyo", "voices": [{"name": "Bianca Alencar"}], "unknown": false},
                {"character": "Sosuke", "voices": [{"name": "?"}], "unknown": true}]},
            {"number": 2, "name": "Audio Corp", "studio": "Audio Corp", "directors": [], "place": [], "year": "", "cast": [
                {"character": "Ponyo", "voices": [{"name": "Pamella Rodrigues"}], "unknown": false}]}]})
    }

    fn session() -> Session {
        let mut s = Session::default();
        let clip = s.execute("file.newBarsAndTone", json!({"name": "Shot", "width": 64, "height": 36, "seconds": 30})).unwrap()["item"].clone();
        s.execute("file.newSequenceFromClip", json!({"items": [clip]})).unwrap();
        s
    }

    /// One caption per known role, in order, each naming its dub; one undo takes them all back.
    #[test]
    fn credits_become_captions_in_one_undo_step() {
        let mut s = session();
        let before = s.execute("captions.list", json!({})).unwrap().to_string();
        let r = s.execute("dubbing.addCaptions", json!({"credits": credits(), "start": 1.0, "each": 2.0})).unwrap();
        assert_eq!(r["added"], json!(2), "the role with an unknown voice is left out");
        let list = s.execute("captions.list", json!({})).unwrap().to_string();
        assert!(list.contains("Ponyo — Bianca Alencar") && list.contains("1ª DUBLAGEM - ÁLAMO"), "{list}");
        assert!(list.contains("Ponyo — Pamella Rodrigues") && list.contains("2ª DUBLAGEM - AUDIO CORP"), "{list}");
        s.undo();
        assert_eq!(s.execute("captions.list", json!({})).unwrap().to_string(), before);
    }

    /// `dub` picks one dub; a dub the page doesn't have is refused, naming the ones it has.
    #[test]
    fn one_dub_can_be_placed_as_markers() {
        let mut s = session();
        let r = s.execute("dubbing.addMarkers", json!({"credits": credits(), "dub": 2})).unwrap();
        assert_eq!(r["added"], json!(1));
        let e = s.execute("dubbing.addMarkers", json!({"credits": credits(), "dub": 3})).unwrap_err().to_string();
        assert!(e.contains("1, 2"), "{e}");
    }
}
