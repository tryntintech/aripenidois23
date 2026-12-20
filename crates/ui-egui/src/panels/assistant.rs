//! The Assistant panel: a conversation with Claude Code (`crate::assistant`).
//!
//! Automation ids: `assistant.input`, `assistant.send`, `assistant.stop`, `assistant.new`,
//! `assistant.agents` (the notice shown while agents may not use this window) and
//! `assistant.agents.settings`.

use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Politeness, Props as _, Show as _, Sizing};
use craft::ui::display::{Shade, Text};
use craft::ui::notices::{Notice, NoticeAction, NoticeLayout};
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;

use crate::FilmcraftApp;
use crate::assistant::Role;

/// Shows the Assistant panel.
pub fn show(app: &mut FilmcraftApp, ui: &mut egui::Ui) {
    poll(app, ui.ctx());
    let rect = ui.max_rect();
    let ui = &mut super::padded_body(ui, rect);

    #[cfg(target_arch = "wasm32")]
    {
        Text::new(tl!("The Assistant runs Claude Code on this computer, so it is only in the desktop app.")).shade(Shade::Muted).show(ui);
        return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if !app.agents.allowed(&app.session.prefs.integrations) {
            let shown = Notice::new(Tone::Neutral, tl!("Claude can answer, but it can't change the project until you let AI agents use this window."))
                .layout(NoticeLayout::Inline)
                .announce(Politeness::Polite)
                .action(NoticeAction::new(tl!("Open AI Integrations")).part("settings"))
                .automation_key("assistant.agents")
                .show(ui);
            if shown.action == Some(0)
                && let Err(e) = crate::panels::settings::open(app, "integrations")
            {
                app.ui.status = e;
            }
            ui.add_space(6.0);
        }

        let busy = app.assistant.busy();
        ui.horizontal(|ui| {
            if Button::new(tl!("New Conversation")).enabled(!app.assistant.entries.is_empty() || busy).automation_key("assistant.new").show(ui).clicked() {
                app.assistant.clear();
            }
            if busy {
                Text::new(tl!("Claude is working…")).shade(Shade::Muted).show(ui);
            }
        });
        ui.add_space(4.0);

        // the conversation fills what the input row leaves
        let input_height = 64.0;
        let list_height = (ui.available_height() - input_height).max(60.0);
        egui::ScrollArea::vertical().max_height(list_height).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            if app.assistant.entries.is_empty() {
                Text::new(tl!("Ask Claude to edit for you: “cut every silence longer than 2 seconds”, “add a marker at each scene change”, “export this sequence as a vertical video”."))
                    .shade(Shade::Muted)
                    .show(ui);
            }
            for entry in &app.assistant.entries {
                match entry.role {
                    Role::User => {
                        Text::new(tl!("You")).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
                        Text::new(entry.text.clone()).show(ui);
                    }
                    Role::Assistant => {
                        Text::new("Claude").role(TypeRole::Caption).shade(Shade::Muted).show(ui);
                        Text::new(entry.text.clone()).show(ui);
                    }
                    Role::Tool => {
                        Text::new(format!("⚙ {}", entry.text)).role(TypeRole::Caption).shade(Shade::Muted).show(ui);
                    }
                    Role::Notice => {
                        Notice::new(Tone::Bad, entry.text.clone()).layout(NoticeLayout::Inline).show(ui);
                    }
                }
                ui.add_space(6.0);
            }
        });

        ui.add_space(4.0);
        let mut send = false;
        ui.horizontal(|ui| {
            let out = TextField::new(tl!("Message to Claude"), Bind::bound(&mut app.assistant.input))
                .placeholder(tl!("Ask Claude to do something in the project…"))
                .submits()
                .sizing(Sizing::Fill)
                .automation_key("assistant.input")
                .show(ui);
            send |= out.submitted;
        });
        ui.horizontal(|ui| {
            if busy {
                if Button::new(tl!("Stop")).automation_key("assistant.stop").show(ui).clicked()
                    && let Some(mut run) = app.assistant.run.take()
                {
                    run.stop();
                    app.assistant.entries.push(crate::assistant::Entry { role: Role::Notice, text: tl!("Stopped.").to_string() });
                }
            } else {
                send |= Button::new(tl!("Send")).enabled(!app.assistant.input.trim().is_empty()).automation_key("assistant.send").show(ui).clicked();
            }
        });
        if send && !busy {
            start_turn(app);
        }
    }
}

/// Sends the typed message as a new turn.
#[cfg(not(target_arch = "wasm32"))]
fn start_turn(app: &mut FilmcraftApp) {
    let prompt = std::mem::take(&mut app.assistant.input).trim().to_string();
    if prompt.is_empty() {
        return;
    }
    app.assistant.entries.push(crate::assistant::Entry { role: Role::User, text: prompt.clone() });
    let cli = crate::assistant::cli_path();
    let args = crate::assistant::args(&prompt, app.assistant.session.as_deref(), &cli);
    // the project's folder when it has one, so Claude's own file tools start beside the project
    let dir = app
        .session
        .path
        .as_deref()
        .and_then(|p| std::path::Path::new(p).parent().map(std::path::Path::to_path_buf))
        .filter(|d| d.is_dir())
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(std::path::PathBuf::from))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    match crate::assistant::Run::start(&crate::assistant::claude_candidates(), &args, &dir) {
        Ok(run) => app.assistant.run = Some(run),
        Err(e) => app.assistant.entries.push(crate::assistant::Entry {
            role: Role::Notice,
            text: tlf!(
                "Claude Code could not start ({error}). Install it from claude.com/claude-code and sign in once by running “claude” in a terminal.",
                error = e
            ),
        }),
    }
}

/// Takes in what the running turn gave since the last pass. Runs in every pass the panel draws.
fn poll(app: &mut FilmcraftApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(run) = app.assistant.run.as_mut() else { return };
        let (events, ended) = run.poll();
        let done = app.assistant.apply(events);
        if done || ended.is_some() {
            app.assistant.run = None;
            if let Some(Some(note)) = ended.filter(|_| !done) {
                app.assistant.entries.push(crate::assistant::Entry { role: Role::Notice, text: note });
            }
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app, ctx);
}
