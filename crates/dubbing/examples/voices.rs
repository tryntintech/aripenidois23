//! Prints the voice print of each audio file given (16 kHz mono `f32` little-endian PCM, as
//! `ffmpeg -ac 1 -ar 16000 -f f32le` writes it), averaged over its voiced windows, as JSON.
//!
//! `cargo run -p filmcraft-dubbing --features voice --example voices -- embedding_model.ckpt a.pcm b.pcm`

use filmcraft_dubbing::{ecapa::Ecapa, voice};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let model = Ecapa::load(std::path::Path::new(&args.next().ok_or("the checkpoint path")?))?;
    let fbank = voice::Fbank::new();
    let mut out = serde_json::Map::new();
    for path in args {
        let bytes = std::fs::read(&path)?;
        // raw 16 kHz f32 PCM, or any file symphonia decodes (resampled with its sinc)
        let pcm: Vec<f32> = match path.rsplit_once('.').map(|(_, e)| e) {
            Some("pcm") => bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
            Some(ext) if std::env::var_os("LINEAR").is_some() => {
                let (mono, rate) = filmcraft_dubbing::decode::decode_mono(bytes, ext)?;
                let ratio = f64::from(rate) / 16_000.0;
                (0..(mono.len() as f64 / ratio) as usize)
                    .map(|k| {
                        let p = k as f64 * ratio;
                        let (i, f) = (p.floor() as usize, (p - p.floor()) as f32);
                        let a = mono.get(i).copied().unwrap_or(0.0);
                        a + (mono.get(i + 1).copied().unwrap_or(a) - a) * f
                    })
                    .collect()
            }
            Some(ext) => filmcraft_dubbing::decode::decode_16k(bytes, ext)?,
            None => return Err("a file with an extension".into()),
        };
        let t0 = std::time::Instant::now();
        let starts = voice::windows(&pcm);
        let mut acc = vec![0.0f32; voice::DIM];
        for &a in &starts {
            let e = model.embed(&fbank.features(&pcm[a..a + voice::WINDOW]))?;
            acc.iter_mut().zip(&e).for_each(|(x, y)| *x += y);
        }
        eprintln!("{path}: {} windows in {:.2?}", starts.len(), t0.elapsed());
        out.insert(path, serde_json::json!(voice::normalize(acc)));
    }
    println!("{}", serde_json::Value::Object(out));
    Ok(())
}
