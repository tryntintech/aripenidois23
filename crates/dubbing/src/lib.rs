//! Dubbing credits for FilmCraft.
//!
//! [`wiki`] reads a page of a Brazilian dubbing wiki (a MediaWiki site such as the Dublagem Wiki)
//! into [`Credits`]: the work's dubs, each dub's studio, directors, place and year, and its cast
//! with voice samples. It reads the HTML the wiki's own API returns (`action=parse`), so nothing
//! here depends on the site's skin. With the `net` feature, [`net`] fetches pages and searches
//! titles over HTTPS.
//!
//! [`voice`] groups the voices of a dialogue track and names them from an index of known voice
//! actors; with the `voice` feature, [`ecapa`] runs the speaker model that gives each window its
//! voice print.
//!
//! The parsing is pure: it takes text and gives data, so the engine's commands, the panel and the
//! tests all share it, and it builds for the web too.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

pub mod audio;
pub mod extract;
pub mod html;
pub mod text;
pub mod voice;
pub mod wiki;

#[cfg(feature = "voice")]
pub mod decode;
#[cfg(feature = "voice")]
pub mod ecapa;
#[cfg(all(feature = "voice", feature = "net"))]
pub mod wiki_voices;

#[cfg(feature = "net")]
pub mod net;

pub use audio::Audio;
pub use extract::{Credits, Dub, Person, Role, extract};
pub use wiki::{Page, WikiError};
