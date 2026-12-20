//! The reader on real pages of the Dublagem Wiki (saved API answers in `fixtures/`).

use filmcraft_dubbing::wiki::page_from_json;
use filmcraft_dubbing::{Credits, Dub};

fn credits(name: &str) -> Credits {
    let path = format!("{}/tests/it/fixtures/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let json = std::fs::read_to_string(&path).unwrap();
    page_from_json("dublagem.fandom.com", &json).unwrap().credits()
}

fn voice<'a>(dub: &'a Dub, character: &str) -> Vec<&'a str> {
    dub.cast.iter().find(|r| r.character == character).map(|r| r.voices.iter().map(|v| v.name.as_str()).collect()).unwrap_or_default()
}

/// One column per dub in the technical-data table: each column is a dub with its own studio and
/// director, even when one studio made two of them.
#[test]
fn kiki_has_four_dubs_numbered_by_the_technical_table() {
    let c = credits("kiki");
    assert_eq!(c.dubs.len(), 4, "{:#?}", c.dubs.iter().map(|d| (&d.name, &d.studio)).collect::<Vec<_>>());
    let studios: Vec<&str> = c.dubs.iter().map(|d| d.studio.as_str()).collect();
    assert_eq!(studios, ["Double Sound", "Vox Mundi", "Vox Mundi", "Mídia P"]);
    assert_eq!(c.dubs[0].directors, ["Marlene Costa"]);
    assert_eq!(c.dubs[2].directors, ["Orlando Viggiani"]);
    assert_eq!(voice(&c.dubs[0], "Kiki"), ["Flávia Saddy"]);
    assert_eq!(voice(&c.dubs[1], "Kiki"), ["Giulia de Brito"]);
    assert_eq!(voice(&c.dubs[2], "Kiki"), ["Sicília Vidal"]);
    assert_eq!(voice(&c.dubs[3], "Kiki"), ["Bia Menezes"]);
    assert!(c.dubs[0].caption(c.dubs.len()).starts_with("1ª DUBLAGEM - DOUBLE SOUND"));
    assert!(c.dubs[3].caption(c.dubs.len()).starts_with("4ª DUBLAGEM - MÍDIA P"));
}

/// Two dubs by column heading, each with its voice and its sample in the column beside it.
#[test]
fn taxi_driver_splits_its_two_dubs_with_their_samples() {
    let c = credits("taxi");
    assert_eq!(c.dubs.len(), 2);
    assert_eq!(c.dubs[0].studio, "BKS");
    assert_eq!(c.dubs[1].studio, "Herbert Richers");
    assert_eq!(c.dubs[1].directors, ["Alexandre Moreno"], "the infobox's 2nd director");
    assert_eq!(voice(&c.dubs[0], "Travis Bickle"), ["Carlos Campanile"]);
    assert_eq!(voice(&c.dubs[1], "Travis Bickle"), ["Reginaldo Primo"]);
    let travis = c.dubs[0].cast.iter().find(|r| r.character == "Travis Bickle").unwrap();
    assert!(!travis.audios.is_empty(), "the ▶ link beside the voice is its sample");
    assert!(c.dubs[0].cast.len() > 5 && c.dubs[1].cast.len() > 5);
}

/// Audio columns headed only by ▶ belong to the voice column before them.
#[test]
fn ponyo_reads_three_dubs_and_their_play_columns() {
    let c = credits("ponyo");
    let studios: Vec<&str> = c.dubs.iter().map(|d| d.studio.as_str()).collect();
    assert_eq!(studios.len(), 3, "{studios:?}");
    assert_eq!(studios[0], "Álamo");
    assert_eq!(studios[1], "Audio Corp");
    assert_eq!(c.dubs[0].directors, ["Úrsula Bezerra"]);
    assert_eq!(voice(&c.dubs[0], "Ponyo"), ["Bianca Alencar"]);
    assert_eq!(voice(&c.dubs[2], "Ponyo"), ["Karen Alegre"]);
    for d in &c.dubs {
        let ponyo = d.cast.iter().find(|r| r.character == "Ponyo").unwrap();
        assert!(!ponyo.audios.is_empty(), "{}: no sample", d.studio);
    }
    assert!(c.poster.is_some());
}
