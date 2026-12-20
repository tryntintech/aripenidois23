//! The Dubbing panel: a dubbing wiki page's credits (`filmcraft_dubbing`), fetched in the
//! background, shown by dub, and placed in the sequence through the `dubbing.*` commands (so the
//! Assistant and other agents can do the same).
//!
//! Automation ids: `dubbing.link`, `dubbing.fetch`, `dubbing.dub`, `dubbing.captions`,
//! `dubbing.markers`, `dubbing.unknown`, `dubbing.downloadVoiceModel`, `dubbing.importIndex`,
//! `dubbing.identify`.
//!
//! Its lower part, Who Is Dubbing, names the voices of the selected clip (`dubbing.identify`,
//! [`filmcraft_engine::dubbing_voice`]), with the credits found above as the cast that earns a bonus.

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::notices::{Notice, NoticeLayout};
use craft::ui::pickers::Select;
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use filmcraft_dubbing::Credits;
use serde_json::json;

use crate::FilmcraftApp;

/// The panel's state for this run.
#[derive(Default)]
pub struct State {
    pub link: String,
    pub credits: Option<Credits>,
    /// The dub to place: its number, or 0 for every dub.
    pub dub: u32,
    pub unknown: bool,
    pub error: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    fetching: Option<std::sync::mpsc::Receiver<Result<Credits, String>>>,
}

impl State {
    fn busy(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.fetching.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }
}

/// Shows the Dubbing panel.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    poll(app, ui.ctx());
    let rect = ui.max_rect();
    let ui = &mut super::padded_body(ui, rect);
    let busy = app.dubbing.busy();

    let mut fetch = false;
    ui.horizontal(|ui| {
        let out = TextField::new(tl!("Wiki page or title"), Bind::bound(&mut app.dubbing.link))
            .placeholder(tl!("Paste a Dublagem Wiki link or type the work's title"))
            .submits()
            .sizing(Sizing::Fill)
            .automation_key("dubbing.link")
            .show(ui);
        fetch |= out.submitted;
    });
    ui.horizontal(|ui| {
        fetch |= Button::new(if busy { tl!("Searching…") } else { tl!("Search") })
            .enabled(!busy && !app.dubbing.link.trim().is_empty())
            .automation_key("dubbing.fetch")
            .show(ui)
            .clicked();
    });
    if fetch && !busy {
        start_fetch(app);
    }
    if let Some(e) = &app.dubbing.error {
        Notice::new(Tone::Bad, e.clone()).layout(NoticeLayout::Inline).show(ui);
    }
    voices(app, ui);
    let Some(credits) = app.dubbing.credits.clone() else {
        Text::new(tl!("Find a work on the Dublagem Wiki to place its voice credits in the sequence: one caption or marker per role, naming the dub."))
            .shade(Shade::Muted)
            .show(ui);
        return;
    };

    ui.add_space(6.0);
    Text::new(credits.title.clone()).role(TypeRole::Title).show(ui);
    let total = credits.dubs.len();
    let mut entries = vec![Entry::new(0u32, tl!("All dubs").to_string())];
    entries.extend(credits.dubs.iter().map(|d| Entry::new(d.number, format!("{} ({})", d.caption(total), d.cast.len()))));
    ui.horizontal(|ui| {
        Select::new(tl!("Dub").to_string(), Bind::bound(&mut app.dubbing.dub), &entries).automation_key("dubbing.dub").show(ui);
        Checkbox::new(Bind::bound(&mut app.dubbing.unknown)).label(tl!("Include voices still unconfirmed")).automation_key("dubbing.unknown").show(ui);
    });
    let (mut captions, mut markers) = (false, false);
    ui.horizontal(|ui| {
        captions = Button::new(tl!("Add as Captions")).automation_key("dubbing.captions").show(ui).clicked();
        markers = Button::new(tl!("Add as Markers")).automation_key("dubbing.markers").show(ui).clicked();
    });
    if captions || markers {
        let mut params = json!({"credits": credits, "unknown": app.dubbing.unknown});
        if app.dubbing.dub != 0 {
            params["dub"] = json!(app.dubbing.dub);
        }
        let id = if captions { "dubbing.addCaptions" } else { "dubbing.addMarkers" };
        match app.session.execute(id, params) {
            Ok(r) => app.ui.status = tlf!("Added {n} dubbing credits.", n = r["added"].as_u64().unwrap_or(0)),
            Err(e) => app.ui.status = e.to_string(),
        }
    }

    ui.add_space(6.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for d in credits.dubs.iter().filter(|d| app.dubbing.dub == 0 || d.number == app.dubbing.dub) {
            Text::new(d.caption(total)).role(TypeRole::Heading).show(ui);
            if !d.directors.is_empty() {
                Text::new(tlf!("Directed by {names}", names = d.directors.join(", "))).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
            }
            for r in &d.cast {
                let line = filmcraft_engine::dubbing::role_line(r);
                let t = Text::new(line);
                if r.unknown {
                    t.shade(Shade::Muted).show(ui)
                } else {
                    t.show(ui)
                };
            }
            ui.add_space(8.0);
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn start_fetch(app: &mut FilmcraftApp) {
    let link = app.dubbing.link.trim().to_string();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(filmcraft_dubbing::net::fetch(&link).map(|p| p.credits()).map_err(|e| e.to_string()));
    });
    app.dubbing.error = None;
    app.dubbing.fetching = Some(rx);
}

#[cfg(target_arch = "wasm32")]
fn start_fetch(app: &mut FilmcraftApp) {
    app.dubbing.error = Some(tl!("Fetching wiki pages is only in the desktop app.").to_string());
}

/// Takes in a finished fetch.
fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(rx) = app.dubbing.fetching.as_ref() else { return };
        match rx.try_recv() {
            Ok(result) => {
                app.dubbing.fetching = None;
                match result {
                    Ok(c) if c.dubs.is_empty() => app.dubbing.error = Some(tl!("The page has no voice credits this panel can read.").to_string()),
                    Ok(c) => {
                        app.dubbing.dub = 0;
                        app.dubbing.credits = Some(c);
                    }
                    Err(e) => app.dubbing.error = Some(e),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(150)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => app.dubbing.fetching = None,
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, ctx);
}

/// Who Is Dubbing: the voice model and index, and the button that names the clip's voices.
fn voices(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    use filmcraft_engine::dubbing_voice as dv;
    ui.add_space(6.0);
    Text::new(tl!("Who Is Dubbing")).role(TypeRole::Heading).show(ui);
    if !dv::available() {
        Text::new(tl!("This build can't identify voices.")).shade(Shade::Muted).show(ui);
        return;
    }
    let model = dv::model_installed();
    let index = !dv::index_sources().is_empty();
    if !model {
        Text::new(tl!("Names the voices of the selected clip. It needs SpeechBrain's speaker model (83 MB, Apache-2.0), downloaded once from Hugging Face."))
            .role(TypeRole::Caption)
            .shade(Shade::Muted)
            .show(ui);
    }
    let mut action = None;
    ui.horizontal(|ui| {
        if !model && Button::new(tl!("Download Voice Model")).automation_key("dubbing.downloadVoiceModel").show(ui).clicked() {
            action = Some(("dubbing.downloadVoiceModel", json!({"wait": false})));
        }
        if Button::new(tl!("Update from the Wiki")).enabled(model).automation_key("dubbing.buildIndex").show(ui).clicked() {
            action = Some(("dubbing.buildIndex", json!({"wait": false})));
        }
        let imported = dv::index_path().is_some_and(|p| p.exists());
        let label = if imported { tl!("Replace Voice Index…") } else { tl!("Import Voice Index…") };
        if Button::new(label).automation_key("dubbing.importIndex").show(ui).clicked() {
            app.pick_ui(craft::host::PickRequest::open("Voice index").filter("JSON", &["json"]), |app, picked| {
                let Some(path) = picked.first_path() else { return };
                app.ui.status = match app.session.execute("dubbing.importIndex", json!({"path": path.to_string_lossy()})) {
                    Ok(r) => tlf!("Voice index imported: {n} voice actors.", n = r["actors"].as_u64().unwrap_or(0)),
                    Err(e) => e.to_string(),
                };
            });
        }
        let ready = model && index;
        if Button::new(tl!("Identify Voices in Clip")).enabled(ready).automation_key("dubbing.identify").show(ui).clicked() {
            let mut params = json!({"wait": false});
            if let Some(c) = &app.dubbing.credits {
                params["credits"] = json!(c);
                if app.dubbing.dub != 0 {
                    params["dub"] = json!(app.dubbing.dub);
                }
            }
            action = Some(("dubbing.identify", params));
        }
    });
    if !index {
        Text::new(tl!("The voice index lists the known voice actors: update it from the Dublagem Wiki's demos (the first time takes a while and goes on in the background), or import the identifier's indice.json.")).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
    }
    if let Some((id, params)) = action {
        app.ui.status = match app.session.execute(id, params) {
            Ok(_) if id == "dubbing.identify" => tl!("Listening to the clip; each voice becomes a marker when it's done.").to_string(),
            Ok(_) if id == "dubbing.buildIndex" => tl!("Updating the voice index from the wiki; you can keep editing.").to_string(),
            Ok(_) => tl!("Downloading the voice model…").to_string(),
            Err(e) => e.to_string(),
        };
    }
}
