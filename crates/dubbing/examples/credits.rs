//! Prints a wiki page's dubbing credits as JSON:
//! `cargo run -p filmcraft-dubbing --features net --example credits -- "Taxi Driver: Motorista de Táxi"`

fn main() {
    let link = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    match filmcraft_dubbing::net::fetch(&link) {
        Ok(page) => {
            let credits = page.credits();
            for d in &credits.dubs {
                eprintln!("{} ({} roles)", d.caption(credits.dubs.len()), d.cast.len());
            }
            println!("{}", serde_json::to_string_pretty(&credits).unwrap_or_default());
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
