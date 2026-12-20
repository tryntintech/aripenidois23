//! Who is dubbing: names the voices of a clip's dialogue and marks when each one speaks.
//!
//! The clip's audio is read the way transcription reads it (16 kHz mono, [`crate::transcript`]),
//! cut into windows, and each window gets a voice print from SpeechBrain's ECAPA-TDNN model
//! (`filmcraft-dubbing`'s `ecapa`). The prints are grouped into voices and matched against the
//! index of known voice actors (`indice.json`, the dubbing identifier's), with a bonus for the cast
//! a dubbing wiki page credits. Each stretch of a voice becomes a marker on the open sequence,
//! named after the actor ("Voice B" when no one matches), in the voice's colour, in one undo step.
//!
//! The model (83 MB, Apache-2.0) is downloaded on request from Hugging Face at a pinned revision
//! and checked against its SHA-256 (`dubbing.downloadVoiceModel`); the index is imported from a
//! file (`dubbing.importIndex`). Both live in FilmCraft's data folder.

use std::collections::HashSet;
use std::path::PathBuf;

use filmcraft_dubbing::voice::{self, Analysis, Index};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, always, bad, str_p};
use crate::{ItemId, Result, Session};

/// The model's folder under the models folder.
pub const MODEL_ID: &str = "ecapa-voxceleb";
/// The revision of `speechbrain/spkrec-ecapa-voxceleb` the file and its digest belong to.
pub const MODEL_REVISION: &str = "0f99f2d0ebe89ac095bcc5903c4dd8f72b367286";
const MODEL_FILE: &str = "embedding_model.ckpt";
const MODEL_BYTES: u64 = 83_316_686;
const MODEL_SHA256: &str = "0575cb64845e6b9a10db9bcb74d5ac32b326b8dc90352671d345e2ee3d0126a2";
/// The largest index file read.
const MAX_INDEX_BYTES: u64 = 64 * 1024 * 1024;
/// The most markers one analysis adds.
const MAX_MARKERS: usize = 2000;
/// One colour per voice, in order (the identifier's).
const COLOURS: [&str; 12] =
    ["#2563eb", "#0f9d76", "#d97706", "#9333ea", "#db2777", "#0891b2", "#65a30d", "#c2410c", "#4f46e5", "#be123c", "#0d9488", "#a16207"];

/// What `dubbing.downloadVoiceModel` fetches: the one file of SpeechBrain's speaker model.
pub fn manifest() -> craft_asr::manifest::ModelManifest {
    let repo = "speechbrain/spkrec-ecapa-voxceleb";
    craft_asr::manifest::ModelManifest {
        id: MODEL_ID.to_string(),
        name: "ECAPA-TDNN speaker model (SpeechBrain)".to_string(),
        repo: repo.to_string(),
        revision: MODEL_REVISION.to_string(),
        license: "Apache-2.0".to_string(),
        source_url: format!("https://huggingface.co/{repo}"),
        files: vec![craft_asr::manifest::ModelFile {
            name: MODEL_FILE.to_string(),
            bytes: MODEL_BYTES,
            sha256: MODEL_SHA256.to_string(),
            url: format!("https://huggingface.co/{repo}/resolve/{MODEL_REVISION}/{MODEL_FILE}"),
        }],
    }
}

fn model_dir() -> Option<PathBuf> {
    crate::transcript::models_dir().map(|d| d.join(MODEL_ID))
}

fn model_path() -> Option<PathBuf> {
    model_dir().map(|d| d.join(MODEL_FILE))
}

/// Where the imported index is kept.
pub fn index_path() -> Option<PathBuf> {
    crate::autosave::default_data_dir().map(|d| d.join("dubbing").join("indice.json"))
}

/// Whether the model file is there at its full size (the download verified its digest).
pub fn model_installed() -> bool {
    model_path().and_then(|p| std::fs::metadata(p).ok()).is_some_and(|m| m.len() == MODEL_BYTES)
}

/// Whether this build can run the model (feature `dubbing-voice`).
pub fn available() -> bool {
    cfg!(feature = "dubbing-voice")
}

fn read_index(path: &std::path::Path) -> std::result::Result<Index, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > MAX_INDEX_BYTES {
        return Err(format!("{}: larger than {} MB", path.display(), MAX_INDEX_BYTES >> 20));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let index = Index::from_json(&text).map_err(|e| format!("{}: not a voice index ({e})", path.display()))?;
    if index.actors() == 0 {
        return Err(format!("{}: the index has no voices", path.display()));
    }
    Ok(index)
}

/// The index built from the wiki's demos (`dubbing.buildIndex`).
pub fn wiki_index_path() -> Option<PathBuf> {
    crate::autosave::default_data_dir().map(|d| d.join("dubbing").join("wiki-indice.json"))
}

/// The folder of indexes that come with the app: `dubbing/` beside the program.
pub fn bundled_index_dir() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("dubbing")))
}

/// Every `.json` in the bundled folder, sorted so the merge order does not depend on the disk.
pub(crate) fn bundled_index_paths() -> Vec<PathBuf> {
    let Some(dir) = bundled_index_dir() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut paths: Vec<PathBuf> =
        entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json"))).collect();
    paths.sort();
    paths
}

/// The index files there are, in the order they are read: imported, bundled, built from the wiki.
pub fn index_sources() -> Vec<(&'static str, PathBuf)> {
    let mut all: Vec<(&'static str, Option<PathBuf>)> = vec![("imported", index_path())];
    all.extend(bundled_index_paths().into_iter().map(|p| ("bundled", Some(p))));
    all.push(("wiki", wiki_index_path()));
    all.into_iter().filter_map(|(k, p)| Some((k, p?))).filter(|(_, p)| p.is_file()).collect()
}

/// Every index there is, together: an actor in several gets every print, and the best one counts.
fn load_index() -> std::result::Result<Index, String> {
    let sources = index_sources();
    if sources.is_empty() {
        return Err("no voice index yet: build one from the wiki (dubbing.buildIndex) or import the identifier's indice.json (dubbing.importIndex)".into());
    }
    let mut index = Index::default();
    for (_, path) in sources {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        index.extend_json(&text).map_err(|e| format!("{}: not a voice index ({e})", path.display()))?;
    }
    if index.actors() == 0 {
        return Err("the voice index has no voices".into());
    }
    Ok(index)
}

/// `dubbing.voiceStatus`: whether the model and the index are ready.
fn status(_s: &mut Session, _p: &Value) -> Result<Value> {
    let index = (!index_sources().is_empty()).then(load_index);
    let sources: Vec<&str> = index_sources().into_iter().map(|(k, _)| k).collect();
    let m = manifest();
    Ok(json!({
        "available": available(),
        "model": {"installed": model_installed(), "bytes": MODEL_BYTES, "license": m.license, "source": m.source_url, "revision": m.revision},
        "index": match index {
            None => json!({"installed": false}),
            Some(Ok(i)) => json!({"installed": true, "actors": i.actors(), "sources": sources}),
            Some(Err(e)) => json!({"installed": false, "error": e}),
        },
    }))
}

/// `dubbing.importIndex {path}`: checks a voice index and keeps a copy in the data folder.
fn import_index(_s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "dubbing.importIndex";
    let from = PathBuf::from(str_p(p, "path").ok_or_else(|| bad(CMD, "need `path`, the index file (indice.json)"))?);
    let index = read_index(&from).map_err(|e| bad(CMD, e))?;
    let to = index_path().ok_or_else(|| bad(CMD, "no data folder"))?;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| bad(CMD, format!("{}: {e}", dir.display())))?;
    }
    std::fs::copy(&from, &to).map_err(|e| bad(CMD, format!("{}: {e}", to.display())))?;
    Ok(json!({"actors": index.actors(), "path": to.display().to_string()}))
}

/// `dubbing.downloadVoiceModel {wait?}`: fetches the model (the notice that asks first shows its
/// size, source and licence, which `dubbing.voiceStatus` gives).
#[cfg(feature = "speech-download")]
fn download(s: &mut Session, p: &Value) -> Result<Value> {
    let dir = model_dir().ok_or_else(|| bad("dubbing.downloadVoiceModel", "no models folder"))?;
    if model_installed() {
        return Ok(json!({"installed": true}));
    }
    let wait = p.get("wait").and_then(Value::as_bool).unwrap_or(true);
    let job = crate::narration::new_job(s, "Download the voice model".into());
    let (prog, res) = (job.progress.clone(), job.result.clone());
    let id = crate::narration::spawn(s, job, wait, "filmcraft-voice-model", move || {
        let t0 = web_time::Instant::now();
        let r = crate::speech_models::fetch_manifest(&manifest(), &dir, &prog).map(|()| "Voice model installed".to_string());
        crate::narration::finish(&prog, &res, r, t0);
    })?;
    Ok(json!({"job": id, "installed": model_installed()}))
}

#[cfg(not(feature = "speech-download"))]
fn download(_s: &mut Session, _p: &Value) -> Result<Value> {
    Err(bad("dubbing.downloadVoiceModel", "this build can't download models"))
}

#[cfg(feature = "dubbing-voice")]
/// The cast that earns the bonus: `cast` (names), or the voices of `credits`/`link` (`dub` picks one).
fn cast_names(p: &Value) -> Result<Vec<String>> {
    const CMD: &str = "dubbing.identify";
    if let Some(list) = p.get("cast").and_then(Value::as_array) {
        return Ok(list.iter().filter_map(Value::as_str).map(str::to_string).collect());
    }
    if p.get("credits").is_none_or(Value::is_null) && str_p(p, "link").is_none() {
        return Ok(Vec::new());
    }
    let credits = crate::dubbing::credits_p(p, CMD)?;
    let dubs = crate::dubbing::dubs_p(&credits, p, CMD)?;
    Ok(dubs.iter().flat_map(|d| d.cast.iter()).filter(|r| !r.unknown).flat_map(|r| r.voices.iter().map(|v| v.name.clone())).collect())
}

/// `dubbing.buildIndex {limit?, refresh?, wait?}`: adds to the wiki index every voice actor of the
/// wiki with demos that it doesn't have yet (all of them again with `refresh`), at most `limit`,
/// saving as it goes; Cancel keeps what is done.
#[cfg(all(feature = "dubbing-voice", feature = "dubbing-net"))]
fn build_index(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "dubbing.buildIndex";
    let path = wiki_index_path().ok_or_else(|| bad(CMD, "no data folder"))?;
    let model = run::model().map_err(|e| bad(CMD, e))?;
    let limit = p.get("limit").and_then(Value::as_u64).map_or(usize::MAX, |n| usize::try_from(n).unwrap_or(usize::MAX));
    let refresh = p.get("refresh").and_then(Value::as_bool).unwrap_or(false);
    let wait = p.get("wait").and_then(Value::as_bool).unwrap_or(true);
    let job = crate::narration::new_job(s, "Update Voice Index".into());
    let (prog, res) = (job.progress.clone(), job.result.clone());
    let id = crate::narration::spawn(s, job, wait, "filmcraft-voice-index", move || {
        let t0 = web_time::Instant::now();
        let r = build::run(&path, &model, limit, refresh, &prog);
        crate::narration::finish(&prog, &res, r, t0);
    })?;
    Ok(json!({"job": id}))
}

#[cfg(not(all(feature = "dubbing-voice", feature = "dubbing-net")))]
fn build_index(_s: &mut Session, _p: &Value) -> Result<Value> {
    Err(bad("dubbing.buildIndex", "this build can't build a voice index"))
}

#[cfg(all(feature = "dubbing-voice", feature = "dubbing-net"))]
mod build {
    use std::collections::HashSet;
    use std::path::Path;
    use std::sync::PoisonError;
    use std::sync::atomic::Ordering;

    use filmcraft_dubbing::ecapa::Ecapa;
    use filmcraft_dubbing::voice::{self, Actor};
    use filmcraft_dubbing::wiki::DEFAULT_HOST;
    use filmcraft_dubbing::wiki_voices as wv;
    use serde::{Deserialize, Serialize};

    /// The wiki index file: the identifier's format, plus the pages that had too little speech, so
    /// the next update doesn't download them again.
    #[derive(Default, Serialize, Deserialize)]
    struct File {
        #[serde(default)]
        versao: u32,
        #[serde(default)]
        dim: usize,
        #[serde(rename = "dubladores", default)]
        actors: Vec<Actor>,
        #[serde(rename = "semFala", default)]
        no_speech: Vec<String>,
    }

    fn key(name: &str) -> String {
        filmcraft_dubbing::text::norm(name).to_lowercase()
    }

    fn read(path: &Path) -> Option<File> {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok())
    }

    fn save(path: &Path, f: &File) -> std::result::Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string(f).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn status(prog: &filmcraft_export::Progress, s: String) {
        *prog.status.lock().unwrap_or_else(PoisonError::into_inner) = s;
    }

    pub(super) fn run(path: &Path, model: &Ecapa, limit: usize, refresh: bool, prog: &filmcraft_export::Progress) -> std::result::Result<String, String> {
        let stop = || prog.cancel.load(Ordering::Relaxed);
        let mut file: File = if refresh { File::default() } else { read(path).unwrap_or_default() };
        (file.versao, file.dim) = (1, voice::DIM);
        // The indexes that came with the app are read-only (beside the exe): the wiki file in the data
        // folder only adds who they don't have, so a fresh install doesn't download every demo again.
        let bundled: Vec<File> = if refresh { Vec::new() } else { super::bundled_index_paths().iter().filter_map(|p| read(p)).collect() };
        let done: HashSet<String> =
            std::iter::once(&file).chain(&bundled).flat_map(|f| f.actors.iter().map(|a| key(&a.name)).chain(f.no_speech.iter().map(|t| key(t)))).collect();
        status(prog, "Listing the wiki's voice actors".into());
        let pages = wv::voice_pages(DEFAULT_HOST, &stop).map_err(|e| e.to_string())?;
        let todo: Vec<_> = pages.iter().filter(|p| !done.contains(&key(&p.actor())) && !done.contains(&key(&p.title))).take(limit).collect();
        prog.total.store(todo.len() as u64, Ordering::Relaxed);
        let fbank = voice::Fbank::new();
        let mut added = 0usize;
        for (i, page) in todo.iter().enumerate() {
            if stop() {
                break;
            }
            status(prog, page.actor());
            // a page that can't be read now is tried again next time
            if let Ok((demos, _)) = wv::demos(DEFAULT_HOST, page, &stop) {
                match wv::actor_print(model, &fbank, &demos, &stop).map_err(|e| e.to_string())? {
                    Some((v, secs)) => {
                        file.actors.push(wv::actor(page, v, secs));
                        added += 1;
                    }
                    None if !stop() && !demos.is_empty() => file.no_speech.push(page.title.clone()),
                    None => {}
                }
            }
            prog.done.store(i as u64 + 1, Ordering::Relaxed);
            if i % 10 == 9 {
                save(path, &file)?;
            }
        }
        save(path, &file)?;
        if stop() {
            return Err(format!("Cancelled; {added} voice actors added, {} in the updates from the wiki", file.actors.len()));
        }
        Ok(format!("{added} voice actors added; {} in the updates from the wiki", file.actors.len()))
    }
}

/// The prints of a clip's voiced windows and their media times, in seconds.
#[cfg(feature = "dubbing-voice")]
mod run {
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex, PoisonError};

    use filmcraft_dubbing::ecapa::Ecapa;
    use filmcraft_dubbing::voice;

    use filmcraft_dubbing::decode;
    use filmcraft_time::Tick;

    use crate::transcript::{AudioSource, Channel, RangeError, read_audio_at};

    static MODEL: Mutex<Option<Arc<Ecapa>>> = Mutex::new(None);

    /// The model, loaded once.
    pub(super) fn model() -> std::result::Result<Arc<Ecapa>, String> {
        let mut slot = MODEL.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(m) = slot.as_ref() {
            return Ok(m.clone());
        }
        let path = super::model_path().filter(|_| super::model_installed()).ok_or("the voice model isn't downloaded yet (dubbing.downloadVoiceModel)")?;
        let m = Arc::new(Ecapa::load(&path).map_err(|e| e.to_string())?);
        *slot = Some(m.clone());
        Ok(m)
    }

    pub(super) struct Prints {
        pub prints: Vec<Vec<f32>>,
        pub starts: Vec<f64>,
    }

    /// The media read at 48 kHz and brought to 16 kHz with the windowed-sinc filter the wiki demos
    /// get, so the clip and the index hear the same band (a straight linear read lets everything
    /// above 8 kHz fold into the speech band). Read in blocks so a long clip never holds 48 kHz
    /// audio whole.
    fn read_16k(source: &AudioSource, range: crate::TimeRange, stop: &dyn Fn() -> bool) -> std::result::Result<(Vec<f32>, Tick), String> {
        const READ_RATE: u32 = 48_000;
        const STEP: u32 = READ_RATE / voice::SAMPLE_RATE;
        // 60 s per block, with 10 ms either side so the filter sees past the block's edges
        const BLOCK: i64 = 60 * READ_RATE as i64;
        const PAD: i64 = 480;
        let why = |e: RangeError| match e {
            RangeError::Read(why) => why,
            RangeError::Speech(why) => why.to_string(),
            RangeError::Stopped => "Cancelled".to_string(),
        };
        let rate = i64::from(READ_RATE);
        let first = range.start.to_units_floor(rate).max(0);
        let end = range.end().to_units_floor(rate).max(first);
        let mut out: Vec<f32> = Vec::new();
        let mut at = first;
        while at < end {
            let (from, to) = ((at - PAD).max(first), (at + BLOCK + PAD).min(end));
            let block = crate::TimeRange::from_bounds(Tick::from_units(from, rate), Tick::from_units(to, rate));
            let (pcm, got) = read_audio_at(source, block, Channel::Mix, READ_RATE, stop).map_err(why)?;
            let pcm = decode::resample(&pcm, READ_RATE, voice::SAMPLE_RATE);
            // the outputs from `at` on, at most one block's worth
            let skip = usize::try_from((at - got.to_units_floor(rate)).max(0) / i64::from(STEP)).unwrap_or(0);
            let keep = usize::try_from(BLOCK.min(end - at) / i64::from(STEP)).unwrap_or(0);
            out.extend(pcm.iter().skip(skip).take(keep));
            at += BLOCK;
        }
        Ok((out, Tick::from_units(first, rate)))
    }

    pub(super) fn prints(
        source: &AudioSource,
        range: crate::TimeRange,
        model: &Ecapa,
        prog: &filmcraft_export::Progress,
    ) -> std::result::Result<Prints, String> {
        let stop = || prog.cancel.load(Ordering::Relaxed);
        *prog.status.lock().unwrap_or_else(PoisonError::into_inner) = "Reading the audio".into();
        let (pcm, first) = read_16k(source, range, &stop)?;
        let windows = voice::windows(&pcm);
        prog.total.store(windows.len() as u64, Ordering::Relaxed);
        *prog.status.lock().unwrap_or_else(PoisonError::into_inner) = format!("Listening to {} windows", windows.len());
        let fbank = voice::Fbank::new();
        let mut out = Prints { prints: Vec::with_capacity(windows.len()), starts: Vec::with_capacity(windows.len()) };
        for (i, &a) in windows.iter().enumerate() {
            if stop() {
                return Err("Cancelled".into());
            }
            let w = pcm.get(a..a + voice::WINDOW).ok_or("a window past the end of the audio")?;
            out.prints.push(model.embed(&fbank.features(w)).map_err(|e| e.to_string())?);
            out.starts.push(first.seconds() + a as f64 / f64::from(voice::SAMPLE_RATE));
            prog.done.store(i as u64 + 1, Ordering::Relaxed);
        }
        Ok(out)
    }
}

/// A background analysis whose markers are placed when it finishes.
pub struct PendingIdentify {
    job: u64,
    epoch: u64,
    item: ItemId,
    cast: Vec<String>,
    result: std::sync::Arc<std::sync::Mutex<Option<(Vec<Vec<f32>>, Vec<f64>)>>>,
}

#[cfg(feature = "dubbing-voice")]
/// The clip to analyse: `item`/`items` (the first), the Project selection, or the first audio clip
/// of the open sequence.
fn target(s: &Session, p: &Value) -> Result<ItemId> {
    crate::transcript::targets(s, p)
        .into_iter()
        .next()
        .ok_or_else(|| bad("dubbing.identify", "no clip with audio: pass `item`, select a clip, or open a sequence"))
}

/// `dubbing.identify {item?, cast?|credits?|link?, dub?, wait?}`.
#[cfg(feature = "dubbing-voice")]
fn identify(s: &mut Session, p: &Value) -> Result<Value> {
    use crate::transcript::{Channel, Span, audio_source, media_ranges};
    const CMD: &str = "dubbing.identify";
    let item = target(s, p)?;
    let cast = cast_names(p)?;
    // checked before any work, so a missing index or model is said at once
    let index = load_index().map_err(|e| bad(CMD, e))?;
    let ranges = media_ranges(s, item, Span::Whole);
    let range = *ranges.first().ok_or_else(|| bad(CMD, "the clip has no audio"))?;
    let source = audio_source(s, item, Channel::Mix, &ranges).map_err(|e| bad(CMD, e))?.ok_or_else(|| bad(CMD, "the clip has no audio"))?;
    let model = run::model().map_err(|e| bad(CMD, e))?;
    if p.get("wait").and_then(Value::as_bool).unwrap_or(true) {
        let prog = filmcraft_export::Progress::default();
        let r = run::prints(&source, range, &model, &prog).map_err(|e| bad(CMD, e))?;
        return place(s, item, &index, &cast, &r.prints, &r.starts);
    }
    let job = crate::narration::new_job(s, "Identify Voices".into());
    let (prog, res) = (job.progress.clone(), job.result.clone());
    let result: std::sync::Arc<std::sync::Mutex<Option<(Vec<Vec<f32>>, Vec<f64>)>>> = std::sync::Arc::default();
    let out = result.clone();
    let id = job.id;
    s.dubbing_jobs.push(PendingIdentify { job: id, epoch: s.document_epoch, item, cast, result });
    crate::narration::spawn(s, job, false, "filmcraft-identify-voices", move || {
        let t0 = web_time::Instant::now();
        let r = run::prints(&source, range, &model, &prog).map(|r| {
            let n = r.prints.len();
            *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((r.prints, r.starts));
            format!("Listened to {n} windows")
        });
        crate::narration::finish(&prog, &res, r, t0);
    })?;
    Ok(json!({"job": id}))
}

#[cfg(not(feature = "dubbing-voice"))]
fn identify(_s: &mut Session, _p: &Value) -> Result<Value> {
    Err(bad("dubbing.identify", "this build can't identify voices"))
}

/// Places the markers of finished background analyses (a document opened meanwhile drops them).
pub(crate) fn poll(s: &mut Session) {
    let mut keep = Vec::new();
    for pending in std::mem::take(&mut s.dubbing_jobs) {
        let done = pending.result.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        match done {
            Some((prints, starts)) if pending.epoch == s.document_epoch => {
                let r = load_index().map_err(|e| bad("dubbing.identify", e)).and_then(|index| place(s, pending.item, &index, &pending.cast, &prints, &starts));
                if let Err(e) = r {
                    s.log.push(crate::panels::Level::Warning, "dubbing.identify", e.to_string());
                }
            }
            Some(_) => {}
            // still running, unless the job ended without a result (failed or cancelled)
            None if s.jobs.iter().any(|j| j.id == pending.job && !j.progress.finished.load(std::sync::atomic::Ordering::Relaxed)) => keep.push(pending),
            None => {}
        }
    }
    s.dubbing_jobs = keep;
}

/// Groups the prints into voices and marks each stretch where the clip sits in the open sequence.
fn place(s: &mut Session, item: ItemId, index: &Index, cast: &[String], prints: &[Vec<f32>], starts: &[f64]) -> Result<Value> {
    let cast_ids: HashSet<usize> = index.cast_ids(cast.iter().map(String::as_str));
    let analysis = voice::analyse(prints, starts, index, &cast_ids);
    let marks = marks(s, item, &analysis);
    let added = marks.len();
    if added > 0 {
        s.one_undo_step_or_none("Identify Dubbing Voices", |s| {
            for m in &marks {
                s.execute("markers.add", m.clone())?;
            }
            Ok(())
        })?;
    }
    let voices: Vec<Value> = analysis
        .voices
        .iter()
        .map(|v| json!({"label": v.label, "name": v.name(), "actor": v.actor, "confidence": v.confidence, "seconds": v.seconds, "candidates": v.candidates}))
        .collect();
    Ok(json!({"voices": voices, "stretches": analysis.stretches, "markers": added, "castMatched": cast_ids.len()}))
}

/// One `markers.add` per stretch per audio clip of `item` in the open sequence.
fn marks(s: &Session, item: ItemId, a: &Analysis) -> Vec<Value> {
    let Some(q) = s.active_sequence() else { return Vec::new() };
    let rate = s.sequence_rate();
    let clips = q.audio_tracks.iter().flat_map(|t| t.items.iter()).filter(|it| it.enabled && it.item == item && !it.reverse && it.speed > 0.0);
    let mut out = Vec::new();
    for it in clips {
        let to_seq = |secs: f64| it.start + crate::Tick::from_seconds_f64((secs - it.source_in.seconds()) / it.speed);
        for st in &a.stretches {
            let (start, end) = (to_seq(st.start), to_seq(st.end));
            if start < it.start || end > it.range().end() || out.len() >= MAX_MARKERS {
                continue;
            }
            let Some(v) = a.voices.get(st.voice) else { continue };
            let comment = v.candidates.iter().take(3).map(|c| format!("{} {:.0}%", c.actor, c.similarity * 100.0)).collect::<Vec<_>>().join(" · ");
            out.push(json!({
                "time": start.0,
                "durationFrames": rate.frame_at(end - start),
                "name": v.name(),
                "comment": format!("Voice {} · {comment}", v.label),
                "color": COLOURS[st.voice % COLOURS.len()],
            }));
        }
    }
    out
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
        journal: false,
        named: crate::commands::NamedKeys::NONE,
    };
    vec![
        spec("dubbing.voiceStatus", "Voice Identification Status", "{}", status),
        spec("dubbing.importIndex", "Import Voice Index", r#"{"path":str}"#, import_index),
        spec("dubbing.downloadVoiceModel", "Download Voice Model", r#"{"wait":bool?}"#, download),
        spec("dubbing.buildIndex", "Update Voice Index from the Wiki", r#"{"limit":n?,"refresh":bool?,"wait":bool?}"#, build_index),
        CommandSpec {
            journal: true,
            ..spec(
                "dubbing.identify",
                "Identify Dubbing Voices",
                r#"{"item":id?,"items":[id]?,"cast":[str]?,"credits":obj?,"link":str?,"dub":n?,"wait":bool?}"#,
                identify,
            )
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_is_valid_and_points_at_hugging_face() {
        let m = manifest();
        m.validate().unwrap();
        assert!(craft_asr::manifest::model_url_allowed(&m.files[0].url));
        assert_eq!(m.total_bytes(), MODEL_BYTES);
    }

    /// Two voices over a clip at the start of the sequence: one marker per stretch, named and
    /// timed in sequence time, in one undo step.
    #[test]
    fn stretches_become_markers() {
        let mut s = Session::default();
        let clip = s.execute("file.newBarsAndTone", json!({"name": "Shot", "width": 64, "height": 36, "seconds": 30})).unwrap()["item"].clone();
        s.execute("file.newSequenceFromClip", json!({"items": [clip]})).unwrap();
        let item = ItemId(clip.as_u64().unwrap());
        let unit = |k: usize| {
            let mut v = vec![0.0f32; voice::DIM];
            v[k] = 1.0;
            v
        };
        let mut index = Index::default();
        index.add("Abner Debret", unit(0));
        index.add("Adna Cruz", unit(1));
        let prints = vec![unit(0), unit(0), unit(1), unit(1)];
        let r = place(&mut s, item, &index, &["Adna Cruz".to_string()], &prints, &[0.0, 1.5, 3.0, 4.5]).unwrap();
        assert_eq!(r["markers"], 2, "{r}");
        assert_eq!(r["castMatched"], 1);
        let names = |s: &Session| s.active_sequence().unwrap().markers.iter().map(|m| (m.name.clone(), m.start.seconds())).collect::<Vec<_>>();
        let list = names(&s);
        assert_eq!(list.len(), 2, "{list:?}");
        assert_eq!(list[0].0, "Abner Debret");
        assert!((list[0].1 - 0.75).abs() < 0.05, "the first stretch starts at the middle of its window: {list:?}");
        assert_eq!(list[1].0, "Adna Cruz");
        s.undo();
        assert!(names(&s).is_empty());
    }
}
