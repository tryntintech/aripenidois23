//! Builds a voice index from the Dublagem Wiki's demos and prints it as JSON.
//!
//! `cargo run -p filmcraft-dubbing --features net,voice --example wiki_index -- embedding_model.ckpt [limit]`

use filmcraft_dubbing::{ecapa::Ecapa, voice, wiki::DEFAULT_HOST, wiki_voices as wv};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let model = Ecapa::load(std::path::Path::new(&args.next().ok_or("the checkpoint path")?))?;
    let limit: usize = args.next().map(|n| n.parse()).transpose()?.unwrap_or(usize::MAX);
    let never = || false;
    let t0 = std::time::Instant::now();
    let pages = wv::voice_pages(DEFAULT_HOST, &never)?;
    eprintln!("{} pages with audio in {:.1?}", pages.len(), t0.elapsed());
    let fbank = voice::Fbank::new();
    let mut actors = Vec::new();
    for page in pages.iter().take(limit) {
        let t = std::time::Instant::now();
        let (demos, failed) = wv::demos(DEFAULT_HOST, page, &never)?;
        if failed > 0 {
            eprintln!("  {failed} file(s) could not be read");
        }
        match wv::actor_print(&model, &fbank, &demos, &never)? {
            Some((v, secs)) => {
                eprintln!("{}: {} demos, {secs} s in {:.1?}", page.actor(), demos.len(), t.elapsed());
                actors.push(wv::actor(page, v, secs));
            }
            None => eprintln!("{}: too little speech", page.actor()),
        }
    }
    println!("{}", voice::index_json(&actors));
    Ok(())
}
