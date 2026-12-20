//! Headless UI test of the Dubbing and Assistant panels: the real `FilmcraftApp` under
//! `egui_kittest`, the panels opened by name and their controls found by automation id.
//!
//! Set `FILMCRAFT_UI_SNAPSHOT_DIR=<dir>` to also render them offscreen with wgpu and write
//! `dubbing-*.png` and `assistant-*.png` there.

use crate::support::{Drive, Launch, builder, demo_session, driver, with_snapshots};
use serde_json::json;

driver!(Driver);

#[test]
fn dubbing_panel_offers_the_wiki_search_and_the_voice_identifier() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    d.ok("ui.panel.show", json!({"panel": "Dubbing"}));
    d.frames(4);
    assert!(d.element("dubbing.link").is_some());
    assert!(d.element("dubbing.fetch").is_some());
    // Who Is Dubbing offers its controls only in a build with the model (feature `dubbing-voice`)
    let voice = filmcraft_engine::dubbing_voice::available();
    assert_eq!(d.element("dubbing.importIndex").is_some(), voice);
    assert_eq!(d.element("dubbing.identify").is_some(), voice);
    d.snapshot("dubbing-empty", Some("dubbing."));
}

#[test]
fn assistant_panel_asks_for_the_agent_link_first() {
    let mut d = Driver::open(demo_session(), with_snapshots(builder()));
    d.ok("ui.panel.show", json!({"panel": "Assistant"}));
    d.frames(4);
    // agents are off by default: the panel points to Settings › AI Integrations instead of chatting
    assert!(d.element("assistant.agents").is_some());
    d.snapshot("assistant-consent", None);
}
