//! Who is dubbing: speaker embeddings of a dialogue track, grouped into voices and matched against
//! an index of known voice actors.
//!
//! The audio is read as 16 kHz mono and cut into 3 s windows every 1.5 s; windows that are mostly
//! quiet are skipped ([`has_voice`]). Each window becomes a 192-dimension voice print (the
//! ECAPA-TDNN model in [`crate::ecapa`], fed by [`fbank`]). [`cluster`] groups the prints into
//! voices and [`Index::rank`] names each voice: the best prototype of every voice actor, with a
//! bonus for the actors credited in the work being edited. [`analyse`] does all of it but the model.
//!
//! The thresholds were calibrated on the index: windows of one voice agree around 0.70, different
//! voices around 0.11; a first place at 0.55 or more is right about 86% of the time, at 0.50 about
//! 71%.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// Samples per second of the audio the model hears.
pub const SAMPLE_RATE: u32 = 16_000;
/// A window: 3 s.
pub const WINDOW: usize = 48_000;
/// The step between windows: 1.5 s, so each window answers for its middle 1.5 s.
pub const HOP: usize = 24_000;
/// The length of a voice print.
pub const DIM: usize = 192;
/// Mel bands of the model's features.
pub const MELS: usize = 80;

/// A window joins a voice at this similarity to its centre.
pub const JOIN: f32 = 0.40;
/// Two voices this similar are one.
pub const MERGE: f32 = 0.55;
/// Below this a voice is not recognised.
pub const RECOGNISED: f32 = 0.50;
/// From this a match is called high.
pub const HIGH: f32 = 0.58;
/// Added to an actor credited in the work: it raised first places from about 45% to 57–60% on works
/// outside the index, where keeping only the cast made it worse.
pub const CAST_BONUS: f32 = 0.10;

const FFT: usize = 400;
const FFT_HOP: usize = 160;
const BINS: usize = FFT / 2 + 1;
const TOP_DB: f32 = 80.0;

/// Whether at least half of a window's 30 ms frames are louder than −40 dBFS.
pub fn has_voice(w: &[f32]) -> bool {
    let frames = w.chunks_exact(480);
    let n = frames.len();
    if n == 0 {
        return false;
    }
    let loud = frames.filter(|f| 20.0 * (rms(f) + 1e-9).log10() > -40.0).count();
    loud * 2 >= n
}

fn rms(f: &[f32]) -> f32 {
    (f.iter().map(|x| x * x).sum::<f32>() / f.len().max(1) as f32).sqrt()
}

/// The start (in samples) of every window of `samples` that has voice.
pub fn windows(samples: &[f32]) -> Vec<usize> {
    if samples.len() < WINDOW {
        return Vec::new();
    }
    (0..=(samples.len() - WINDOW) / HOP).map(|j| j * HOP).filter(|&a| samples.get(a..a + WINDOW).is_some_and(has_voice)).collect()
}

/// The model's input features: 80 log-mel bands every 10 ms (25 ms Hamming windows, centred, zero
/// padded), in dB with an 80 dB floor below the loudest band, minus each band's mean over the
/// window. This is SpeechBrain's `Fbank` with sentence mean normalisation.
pub struct Fbank {
    window: Vec<f32>,
    cos: Vec<f32>,
    sin: Vec<f32>,
    /// Per band: the first bin and its weights.
    bands: Vec<(usize, Vec<f32>)>,
}

impl Default for Fbank {
    fn default() -> Self {
        Self::new()
    }
}

impl Fbank {
    /// The tables for 16 kHz audio.
    pub fn new() -> Self {
        let window = (0..FFT).map(|n| 0.54 - 0.46 * (2.0 * std::f64::consts::PI * n as f64 / FFT as f64).cos()).map(|v| v as f32).collect();
        let (mut cos, mut sin) = (Vec::with_capacity(BINS * FFT), Vec::with_capacity(BINS * FFT));
        for k in 0..BINS {
            for n in 0..FFT {
                let a = 2.0 * std::f64::consts::PI * ((k * n) % FFT) as f64 / FFT as f64;
                cos.push(a.cos() as f32);
                sin.push(a.sin() as f32);
            }
        }
        Fbank { window, cos, sin, bands: mel_bands() }
    }

    /// The features of `w`, one row of [`MELS`] values per 10 ms frame.
    pub fn features(&self, w: &[f32]) -> Vec<[f32; MELS]> {
        let frames = 1 + w.len() / FFT_HOP;
        let mut out: Vec<[f32; MELS]> = (0..frames).map(|t| self.frame(w, t)).collect();
        let top = out.iter().flat_map(|r| r.iter().copied()).fold(f32::NEG_INFINITY, f32::max) - TOP_DB;
        let mut mean = [0.0f32; MELS];
        for row in &mut out {
            for (v, m) in row.iter_mut().zip(&mut mean) {
                *v = v.max(top);
                *m += *v;
            }
        }
        let n = out.len().max(1) as f32;
        for row in &mut out {
            for (v, m) in row.iter_mut().zip(&mean) {
                *v -= m / n;
            }
        }
        out
    }

    fn frame(&self, w: &[f32], t: usize) -> [f32; MELS] {
        // centred: frame t covers samples t*hop - 200 .. t*hop + 200, zeros outside
        let start = (t * FFT_HOP) as isize - (FFT / 2) as isize;
        let x: Vec<f32> = (0..FFT)
            .map(|n| {
                let i = start + n as isize;
                let s = usize::try_from(i).ok().and_then(|i| w.get(i)).copied().unwrap_or(0.0);
                s * self.window.get(n).copied().unwrap_or(0.0)
            })
            .collect();
        let power: Vec<f32> = (0..BINS)
            .map(|k| {
                let (c, s) = (&self.cos[k * FFT..(k + 1) * FFT], &self.sin[k * FFT..(k + 1) * FFT]);
                let re: f32 = x.iter().zip(c).map(|(a, b)| a * b).sum();
                let im: f32 = x.iter().zip(s).map(|(a, b)| a * b).sum();
                re * re + im * im
            })
            .collect();
        let mut row = [0.0f32; MELS];
        for (v, (first, weights)) in row.iter_mut().zip(&self.bands) {
            let e: f32 = weights.iter().zip(power.iter().skip(*first)).map(|(a, b)| a * b).sum();
            *v = 10.0 * e.max(1e-10).log10();
        }
        row
    }
}

/// Triangular filters on the mel scale from 0 to 8 kHz over the 201 bins, as SpeechBrain builds them.
fn mel_bands() -> Vec<(usize, Vec<f32>)> {
    let mel = |hz: f64| 2595.0 * (1.0 + hz / 700.0).log10();
    let hz = |m: f64| 700.0 * (10f64.powf(m / 2595.0) - 1.0);
    let top = mel(8000.0);
    let points: Vec<f64> = (0..MELS + 2).map(|i| hz(top * i as f64 / (MELS + 1) as f64)).collect();
    (0..MELS)
        .map(|b| {
            let (centre, band) = (points[b + 1], points[b + 1] - points[b]);
            let weights: Vec<f32> = (0..BINS)
                .map(|k| {
                    let slope = (8000.0 * k as f64 / (BINS - 1) as f64 - centre) / band;
                    (slope + 1.0).min(1.0 - slope).max(0.0) as f32
                })
                .collect();
            let first = weights.iter().position(|&w| w > 0.0).unwrap_or(0);
            let last = weights.iter().rposition(|&w| w > 0.0).map_or(first, |l| l + 1);
            (first, weights.get(first..last).map(<[f32]>::to_vec).unwrap_or_default())
        })
        .collect()
}

/// The dot product of two prints (their similarity, when both are unit length).
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// `v` scaled to unit length (unchanged when it is all zeros).
pub fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

fn sum_into(acc: &mut [f32], v: &[f32]) {
    acc.iter_mut().zip(v).for_each(|(a, b)| *a += b);
}

fn nearest(centres: &[Vec<f32>], e: &[f32]) -> Option<(usize, f32)> {
    centres.iter().enumerate().map(|(k, c)| (k, dot(c, e))).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Groups unit-length prints into voices: each print joins the nearest voice at [`JOIN`] or starts
/// one; four passes then recompute the centres, merge voices at [`MERGE`] and reassign; last, a
/// voice of a single window goes to its nearest voice of two or more. Gives each print's voice
/// (numbered from 0 in order of first appearance) and the number of voices.
pub fn cluster(prints: &[Vec<f32>]) -> (Vec<usize>, usize) {
    let mut centres: Vec<Vec<f32>> = Vec::new();
    let mut member = Vec::with_capacity(prints.len());
    for e in prints {
        match nearest(&centres, e) {
            Some((k, s)) if s >= JOIN => {
                member.push(k);
                if let Some(c) = centres.get_mut(k) {
                    sum_into(c, e);
                    *c = normalize(std::mem::take(c));
                }
            }
            _ => {
                member.push(centres.len());
                centres.push(e.clone());
            }
        }
    }
    for _ in 0..4 {
        centres = recentre(prints, &member, centres.len());
        merge_close(&mut centres);
        for (m, e) in member.iter_mut().zip(prints) {
            *m = nearest(&centres, e).map_or(0, |(k, _)| k);
        }
    }
    fold_singletons(prints, &mut member, &centres);
    renumber(member)
}

fn recentre(prints: &[Vec<f32>], member: &[usize], n: usize) -> Vec<Vec<f32>> {
    let mut acc = vec![vec![0.0f32; DIM]; n];
    let mut count = vec![0usize; n];
    for (e, &m) in prints.iter().zip(member) {
        if let (Some(a), Some(c)) = (acc.get_mut(m), count.get_mut(m)) {
            sum_into(a, e);
            *c += 1;
        }
    }
    acc.into_iter().zip(count).filter(|(_, c)| *c > 0).map(|(a, _)| normalize(a)).collect()
}

fn merge_close(centres: &mut Vec<Vec<f32>>) {
    let mut a = 0;
    while a < centres.len() {
        let mut b = centres.len() - 1;
        while b > a {
            if dot(&centres[a], &centres[b]) >= MERGE {
                let gone = centres.remove(b);
                sum_into(&mut centres[a], &gone);
                centres[a] = normalize(std::mem::take(&mut centres[a]));
            }
            b -= 1;
        }
        a += 1;
    }
}

fn fold_singletons(prints: &[Vec<f32>], member: &mut [usize], centres: &[Vec<f32>]) {
    if centres.len() < 2 {
        return;
    }
    let mut count = vec![0usize; centres.len()];
    member.iter().for_each(|&m| count[m] += 1);
    for (m, e) in member.iter_mut().zip(prints) {
        if count[*m] >= 2 {
            continue;
        }
        let best = centres.iter().enumerate().filter(|&(k, _)| k != *m && count[k] >= 2).max_by(|a, b| dot(a.1, e).total_cmp(&dot(b.1, e)));
        if let Some((k, _)) = best {
            *m = k;
        }
    }
}

fn renumber(member: Vec<usize>) -> (Vec<usize>, usize) {
    let mut used: Vec<usize> = Vec::new();
    let member = member
        .into_iter()
        .map(|m| match used.iter().position(|&u| u == m) {
            Some(i) => i,
            None => {
                used.push(m);
                used.len() - 1
            }
        })
        .collect();
    (member, used.len())
}

/// One voice actor of the index, as the identifier's `indice.json` stores it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Actor {
    #[serde(rename = "nome")]
    pub name: String,
    /// Works (wiki page names) whose labelled dialogue the print came from.
    #[serde(rename = "obras", default)]
    pub works: Vec<String>,
    /// Whether the print includes the actor's demos on the wiki.
    #[serde(default)]
    pub fandom: bool,
    /// Seconds of audio behind the print.
    #[serde(rename = "seg", default)]
    pub seconds: f32,
    /// The print.
    pub v: Vec<f32>,
}

#[derive(Deserialize)]
struct IndexFile {
    #[serde(rename = "dubladores")]
    actors: Vec<Actor>,
}

/// The actors of an index file.
pub fn actors_from_json(text: &str) -> Result<Vec<Actor>, serde_json::Error> {
    Ok(serde_json::from_str::<IndexFile>(text)?.actors)
}

/// An index file of `actors`, in the identifier's format.
pub fn index_json(actors: &[Actor]) -> String {
    serde_json::json!({"versao": 1, "dim": DIM, "dubladores": actors}).to_string()
}

/// The known voices: one prototype or more per actor.
#[derive(Clone, Debug, Default)]
pub struct Index {
    names: Vec<String>,
    keys: Vec<String>,
    /// (actor, unit-length print)
    prototypes: Vec<(usize, Vec<f32>)>,
}

/// A candidate for a voice: the actor, the score with the cast bonus, and the bare similarity.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Candidate {
    pub actor: String,
    pub score: f32,
    pub similarity: f32,
    /// Credited in the work.
    pub cast: bool,
}

impl Index {
    /// Reads the identifier's index (`{"dubladores": [{"nome", "obras", "fandom", "seg", "v"}]}`);
    /// prints that are not [`DIM`] long or not finite are left out.
    pub fn from_json(text: &str) -> Result<Index, serde_json::Error> {
        let mut index = Index::default();
        index.extend_json(text)?;
        Ok(index)
    }

    /// Adds the actors of another index file (an actor in both gets both prints).
    pub fn extend_json(&mut self, text: &str) -> Result<usize, serde_json::Error> {
        let actors = actors_from_json(text)?;
        Ok(actors.into_iter().filter(|a| self.add(&a.name, a.v.clone())).count())
    }

    /// Adds a print for `name` (a voice the user named, say); refused when malformed.
    pub fn add(&mut self, name: &str, v: Vec<f32>) -> bool {
        let name = crate::text::clean(name);
        if name.is_empty() || v.len() != DIM || !v.iter().all(|x| x.is_finite()) {
            return false;
        }
        let key = crate::text::norm(&name).to_lowercase();
        let actor = match self.keys.iter().position(|k| *k == key) {
            Some(i) => i,
            None => {
                self.names.push(name);
                self.keys.push(key);
                self.names.len() - 1
            }
        };
        self.prototypes.push((actor, normalize(v)));
        true
    }

    /// How many actors the index knows.
    pub fn actors(&self) -> usize {
        self.names.len()
    }

    /// The actors whose names (accents and case folded) are in `cast`.
    pub fn cast_ids<'a>(&self, cast: impl IntoIterator<Item = &'a str>) -> HashSet<usize> {
        let wanted: HashSet<String> = cast.into_iter().map(|n| crate::text::norm(n).to_lowercase()).collect();
        self.keys.iter().enumerate().filter(|(_, k)| wanted.contains(*k)).map(|(i, _)| i).collect()
    }

    /// The `n` best actors for the print `c`: each actor's best prototype, plus [`CAST_BONUS`] when
    /// credited in the work.
    pub fn rank(&self, c: &[f32], cast: &HashSet<usize>, n: usize) -> Vec<Candidate> {
        let mut best = vec![f32::NEG_INFINITY; self.names.len()];
        for (actor, v) in &self.prototypes {
            if let Some(b) = best.get_mut(*actor) {
                *b = b.max(dot(c, v));
            }
        }
        let mut ranked: Vec<(f32, usize, f32)> =
            best.into_iter().enumerate().map(|(i, s)| (if cast.contains(&i) { s + CAST_BONUS } else { s }, i, s)).collect();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        ranked
            .into_iter()
            .take(n)
            .map(|(score, i, similarity)| Candidate { actor: self.names.get(i).cloned().unwrap_or_default(), score, similarity, cast: cast.contains(&i) })
            .collect()
    }
}

/// How sure a voice's name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    High,
    Medium,
    /// Below [`RECOGNISED`]: no name.
    Unknown,
}

/// One voice of the track.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    /// "A", "B", … in order of how much the voice speaks.
    pub label: String,
    /// The recognised actor, if any.
    pub actor: Option<String>,
    pub confidence: Confidence,
    /// Seconds the voice speaks.
    pub seconds: f32,
    /// The best candidates, first to fourth.
    pub candidates: Vec<Candidate>,
    /// The voice's print (unit length), so a name the user gives can be kept with it.
    #[serde(skip)]
    pub print: Vec<f32>,
}

impl Voice {
    /// "Abner Debret" or "Voice A".
    pub fn name(&self) -> String {
        self.actor.clone().unwrap_or_else(|| format!("Voice {}", self.label))
    }
}

/// A stretch of one voice, in seconds from the start of the analysed audio.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Stretch {
    pub voice: usize,
    pub start: f64,
    pub end: f64,
}

/// The voices of a track and when each speaks.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Analysis {
    pub voices: Vec<Voice>,
    pub stretches: Vec<Stretch>,
}

fn label(i: usize) -> String {
    let letter = |n: usize| char::from(b'A' + (n % 26) as u8);
    if i < 26 { letter(i).to_string() } else { format!("A{}", letter(i - 26)) }
}

/// Groups the prints (one per window, starting at `starts` seconds) into voices, names them from
/// `index` with a bonus for `cast`, and joins consecutive windows of one voice into stretches.
pub fn analyse(prints: &[Vec<f32>], starts: &[f64], index: &Index, cast: &HashSet<usize>) -> Analysis {
    if prints.is_empty() {
        return Analysis::default();
    }
    let (member, n) = cluster(prints);
    let mut acc = vec![(vec![0.0f32; DIM], 0usize); n];
    for (e, &m) in prints.iter().zip(&member) {
        if let Some((a, c)) = acc.get_mut(m) {
            sum_into(a, e);
            *c += 1;
        }
    }
    // the voices that speak most come first
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&k| std::cmp::Reverse(acc[k].1));
    let voices = order
        .iter()
        .enumerate()
        .map(|(rank, &k)| {
            let print = normalize(acc[k].0.clone());
            let candidates = index.rank(&print, cast, 4);
            let top = candidates.first();
            let score = top.map_or(f32::NEG_INFINITY, |c| c.score);
            let confidence = if score < RECOGNISED {
                Confidence::Unknown
            } else if score >= HIGH {
                Confidence::High
            } else {
                Confidence::Medium
            };
            let actor = (confidence != Confidence::Unknown).then(|| top.map(|c| c.actor.clone())).flatten();
            Voice { label: label(rank), actor, confidence, seconds: acc[k].1 as f32 * 1.5, candidates, print }
        })
        .collect();
    let mut stretches: Vec<Stretch> = Vec::new();
    let half = HOP as f64 / SAMPLE_RATE as f64 / 2.0;
    let len = HOP as f64 / SAMPLE_RATE as f64;
    for (&m, &t) in member.iter().zip(starts) {
        let voice = order.iter().position(|&k| k == m).unwrap_or(0);
        let (start, end) = (t + half, t + half + len);
        match stretches.last_mut() {
            Some(last) if last.voice == voice && start - last.end < 0.01 => last.end = end,
            _ => stretches.push(Stretch { voice, start, end }),
        }
    }
    Analysis { voices, stretches }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(seed: u32) -> Vec<f32> {
        let mut s = seed.wrapping_mul(2_654_435_761).max(1);
        normalize(
            (0..DIM)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    (s % 2000) as f32 / 1000.0 - 1.0
                })
                .collect(),
        )
    }

    fn near(v: &[f32], seed: u32, amount: f32) -> Vec<f32> {
        normalize(v.iter().zip(unit(seed)).map(|(a, b)| a + amount * b).collect())
    }

    #[test]
    fn quiet_windows_have_no_voice() {
        assert!(!has_voice(&[0.0; WINDOW]));
        let tone: Vec<f32> = (0..WINDOW).map(|i| 0.3 * (i as f32 * 0.05).sin()).collect();
        assert!(has_voice(&tone));
        let mut half = tone.clone();
        half[..WINDOW * 3 / 4].fill(0.0);
        assert!(!has_voice(&half), "a window that is three quarters silence is skipped");
        assert_eq!(windows(&[0.1; WINDOW + HOP * 2]), vec![0, HOP, 2 * HOP]);
    }

    #[test]
    fn features_have_one_row_per_10ms_and_zero_mean() {
        let tone: Vec<f32> = (0..WINDOW).map(|i| 0.3 * (i as f32 * 0.2).sin()).collect();
        let f = Fbank::new().features(&tone);
        assert_eq!(f.len(), 301);
        for band in 0..MELS {
            let mean: f32 = f.iter().map(|r| r[band]).sum::<f32>() / f.len() as f32;
            assert!(mean.abs() < 1e-3, "band {band} mean {mean}");
        }
    }

    #[test]
    fn prints_group_into_their_voices() {
        let (a, b) = (unit(1), unit(2));
        let mut prints = Vec::new();
        for i in 0..6 {
            prints.push(near(&a, 100 + i, 0.6));
            prints.push(near(&b, 200 + i, 0.6));
        }
        // one stray window of a third voice joins the nearest group
        prints.push(near(&a, 999, 1.2));
        let (member, n) = cluster(&prints);
        assert_eq!(n, 2, "{member:?}");
        assert!(member.iter().step_by(2).take(6).all(|&m| m == member[0]));
        assert!(member.iter().skip(1).step_by(2).take(6).all(|&m| m == member[1]));
        assert_ne!(member[0], member[1]);
    }

    #[test]
    fn voices_are_named_with_the_cast_bonus_and_stretches_join() {
        let (a, b) = (unit(1), unit(2));
        let mut index = Index::default();
        assert!(index.add("Abner Debret", a.clone()));
        assert!(index.add("Adna Cruz", b.clone()));
        assert!(!index.add("Bad", vec![0.0; 3]));
        // a voice halfway between the two: the cast decides
        let mid = normalize(a.iter().zip(&b).map(|(x, y)| x + y * 0.95).collect());
        let cast = index.cast_ids(["adna cruz"]);
        let top = index.rank(&mid, &cast, 2);
        assert_eq!(top[0].actor, "Adna Cruz");
        assert!(top[0].cast);
        let prints = vec![a.clone(), a.clone(), a.clone(), b.clone(), b.clone()];
        let starts = [0.0, 1.5, 3.0, 4.5, 6.0];
        let r = analyse(&prints, &starts, &index, &HashSet::new());
        assert_eq!(r.voices.len(), 2);
        assert_eq!(r.voices[0].name(), "Abner Debret");
        assert_eq!(r.voices[0].confidence, Confidence::High);
        assert_eq!(r.voices[0].seconds, 4.5);
        assert_eq!(r.stretches, vec![Stretch { voice: 0, start: 0.75, end: 5.25 }, Stretch { voice: 1, start: 5.25, end: 8.25 }]);
        let unknown = analyse(&[unit(7), unit(7)], &[0.0, 1.5], &index, &HashSet::new());
        assert_eq!(unknown.voices[0].name(), "Voice A");
    }
}
