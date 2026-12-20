//! The Assistant: a conversation with Claude Code inside FilmCraft.
//!
//! Each message the person sends runs the Claude Code command-line program installed on this
//! computer (`claude`, signed in with the person's own Claude account) once, in print mode with
//! streamed JSON output, resuming the conversation's session so the replies keep their context.
//! Claude Code reaches this window through FilmCraft's own MCP server (`filmcraft-cli mcp`, the
//! agent link of Settings ▸ AI Integrations), so it can run every engine command a panel can.
//!
//! Nothing here talks to a server: the program does, with the person's account. While the agent
//! link is off, Claude Code can still answer, but it cannot act on the project; the panel says so.
//!
//! The pure parts (arguments, the MCP configuration, reading the stream) are testable without a
//! window or a `claude` program; [`Run`] owns the child process and its reader thread.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// Who wrote an entry of the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The person.
    User,
    /// Claude's reply text.
    Assistant,
    /// A tool Claude used (shown as one muted line).
    Tool,
    /// A note from FilmCraft itself: an error, a program that could not start.
    Notice,
}

/// One entry of the conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub role: Role,
    pub text: String,
}

/// What one line of Claude Code's `stream-json` output says, as far as the panel needs it.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The session id, for `--resume` on the next message.
    Session(String),
    /// Reply text.
    Text(String),
    /// A tool call: its name and a short summary of its input.
    Tool { name: String, summary: String },
    /// The turn ended; `error` is set when it failed.
    Done { error: Option<String> },
}

/// The names Claude Code gives FilmCraft's MCP tools: `mcp__<server>__<tool>`.
pub const MCP_SERVER: &str = "filmcraft";

/// The instructions appended to Claude Code's system prompt.
pub const SYSTEM_PROMPT: &str = "You are running inside FilmCraft, a video editor, as its built-in assistant. \
The person talks to you from FilmCraft's Assistant panel. Use the filmcraft MCP tools to look at and change \
the open project: list commands, run commands, inspect the UI. Prefer doing the work over explaining how. \
Before a change that is hard to undo (deleting media, overwriting files, exporting over a file), ask first. \
Answer in the language the person writes in.";

/// The `--mcp-config` JSON that gives Claude Code FilmCraft's MCP server, started from `cli`.
pub fn mcp_config(cli: &Path) -> String {
    json!({"mcpServers": {MCP_SERVER: {"command": cli.to_string_lossy(), "args": ["mcp"]}}}).to_string()
}

/// The arguments for one turn: `prompt`, resuming `session` when there is one.
pub fn args(prompt: &str, session: Option<&str>, cli: &Path) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-p".into(),
        prompt.into(),
        "--output-format".into(),
        "stream-json".into(),
        "--verbose".into(),
        "--mcp-config".into(),
        mcp_config(cli),
        // every tool of FilmCraft's own server runs without a prompt: the panel has no way to answer one
        "--allowedTools".into(),
        format!("mcp__{MCP_SERVER}"),
        "--append-system-prompt".into(),
        SYSTEM_PROMPT.into(),
    ];
    if let Some(s) = session.filter(|s| !s.is_empty()) {
        a.push("--resume".into());
        a.push(s.into());
    }
    a
}

/// A short, one-line summary of a tool's input, at most `max` characters.
fn summarize(input: &Value, max: usize) -> String {
    let text = match input {
        Value::Object(map) => {
            // the command id is what a person recognises; otherwise the whole input
            map.get("command").or_else(|| map.get("method")).and_then(Value::as_str).map_or_else(|| input.to_string(), str::to_string)
        }
        Value::Null => String::new(),
        other => other.to_string(),
    };
    let mut out: String = text.chars().filter(|c| !c.is_control()).take(max).collect();
    if text.chars().count() > max {
        out.push('…');
    }
    out
}

/// The panel's view of a tool name: `mcp__filmcraft__command_run` → `command_run`.
fn tool_name(name: &str) -> String {
    name.strip_prefix("mcp__").and_then(|rest| rest.split_once("__").map(|(_, tool)| tool)).unwrap_or(name).to_string()
}

/// Reads one line of `stream-json` output. Lines the panel has no use for (hooks, partial
/// messages, tool results) give nothing; a line that is not JSON gives nothing either.
pub fn parse_line(line: &str) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { return Vec::new() };
    let mut out = Vec::new();
    match v.get("type").and_then(Value::as_str) {
        Some("system") => {
            if v.get("subtype").and_then(Value::as_str) == Some("init")
                && let Some(id) = v.get("session_id").and_then(Value::as_str)
            {
                out.push(Event::Session(id.to_string()));
            }
        }
        Some("assistant") => {
            for part in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = part.get("text").and_then(Value::as_str).filter(|t| !t.trim().is_empty()) {
                            out.push(Event::Text(t.to_string()));
                        }
                    }
                    Some("tool_use") => out.push(Event::Tool {
                        name: tool_name(part.get("name").and_then(Value::as_str).unwrap_or("?")),
                        summary: summarize(part.get("input").unwrap_or(&Value::Null), 80),
                    }),
                    _ => {}
                }
            }
        }
        Some("result") => {
            if let Some(id) = v.get("session_id").and_then(Value::as_str) {
                out.push(Event::Session(id.to_string()));
            }
            let failed =
                v.get("is_error").and_then(Value::as_bool).unwrap_or(false) || v.get("subtype").and_then(Value::as_str).is_some_and(|s| s != "success");
            let error = failed.then(|| v.get("result").and_then(Value::as_str).map_or_else(|| line.trim().chars().take(300).collect(), str::to_string));
            out.push(Event::Done { error });
        }
        _ => {}
    }
    out
}

/// Where `filmcraft-cli` is: beside this program when it ships there, otherwise by name on `PATH`.
pub fn cli_path() -> PathBuf {
    let name = if cfg!(windows) { "filmcraft-cli.exe" } else { "filmcraft-cli" };
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join(name))).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(name))
}

/// The Claude Code programs to try, in order: `FILMCRAFT_CLAUDE` when set, then the native
/// installer's places, then `claude` on `PATH` (on Windows also the npm `claude.cmd` shim).
pub fn claude_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("FILMCRAFT_CLAUDE").filter(|p| !p.is_empty()) {
        out.push(PathBuf::from(p));
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    if let Some(home) = home {
        let exe = if cfg!(windows) { "claude.exe" } else { "claude" };
        out.push(home.join(".local").join("bin").join(exe));
        out.push(home.join(".claude").join("local").join(exe));
    }
    out.push(PathBuf::from("claude"));
    if cfg!(windows) {
        out.push(PathBuf::from("claude.cmd"));
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::Run;

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::io::{BufRead, BufReader, Read};
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{Receiver, channel};

    use super::Event;

    /// One running turn: the `claude` process and the events its output has given so far.
    pub struct Run {
        child: Child,
        events: Receiver<Event>,
        stderr: Receiver<String>,
    }

    impl Run {
        /// Starts a turn: the first program of `candidates` that starts, with `args`, in `dir`.
        pub fn start(candidates: &[std::path::PathBuf], args: &[String], dir: &std::path::Path) -> Result<Run, String> {
            let mut last = String::new();
            for program in candidates {
                let mut cmd = Command::new(program);
                cmd.args(args).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    // no console window flashes up behind the editor
                    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                    cmd.creation_flags(CREATE_NO_WINDOW);
                }
                match cmd.spawn() {
                    Ok(mut child) => {
                        let (tx, events) = channel();
                        if let Some(out) = child.stdout.take() {
                            std::thread::spawn(move || {
                                for line in BufReader::new(out).lines().map_while(Result::ok) {
                                    for e in super::parse_line(&line) {
                                        if tx.send(e).is_err() {
                                            return;
                                        }
                                    }
                                }
                            });
                        }
                        let (etx, stderr) = channel();
                        if let Some(mut err) = child.stderr.take() {
                            std::thread::spawn(move || {
                                let mut s = String::new();
                                // bounded: a chatty program can't fill the editor's memory
                                let _ = err.by_ref().take(64 * 1024).read_to_string(&mut s);
                                let _ = etx.send(s);
                            });
                        }
                        return Ok(Run { child, events, stderr });
                    }
                    Err(e) => last = format!("{}: {e}", program.display()),
                }
            }
            Err(last)
        }

        /// The events that arrived since the last call, and whether the process has ended (with
        /// what it wrote to stderr, when it ended without saying the turn was done).
        pub fn poll(&mut self) -> (Vec<Event>, Option<Option<String>>) {
            let events: Vec<Event> = self.events.try_iter().collect();
            let ended = match self.child.try_wait() {
                Ok(Some(status)) => {
                    // the reader may still hold the last lines: wait for them briefly
                    let rest: Vec<Event> = self.events.recv_timeout(std::time::Duration::from_millis(200)).into_iter().chain(self.events.try_iter()).collect();
                    let stderr = self.stderr.recv_timeout(std::time::Duration::from_millis(200)).unwrap_or_default();
                    let mut all = events;
                    all.extend(rest);
                    let note = (!status.success()).then(|| if stderr.trim().is_empty() { format!("{status}") } else { stderr.trim().to_string() });
                    return (all, Some(note));
                }
                Ok(None) => None,
                Err(e) => Some(Some(e.to_string())),
            };
            (events, ended)
        }

        /// Stops the turn.
        pub fn stop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Drop for Run {
        fn drop(&mut self) {
            if matches!(self.child.try_wait(), Ok(None)) {
                self.stop();
            }
        }
    }
}

/// The Assistant panel's state for this run (not saved with the project).
#[derive(Default)]
pub struct Assistant {
    pub entries: Vec<Entry>,
    pub input: String,
    pub session: Option<String>,
    #[cfg(not(target_arch = "wasm32"))]
    pub run: Option<Run>,
}

impl Assistant {
    /// Whether a turn is running.
    pub fn busy(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.run.is_some()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// Takes in what a turn gave: the session id, reply text and tool lines; `Done` ends the turn.
    pub fn apply(&mut self, events: Vec<Event>) -> bool {
        let mut done = false;
        for e in events {
            match e {
                Event::Session(id) => self.session = Some(id),
                Event::Text(t) => match self.entries.last_mut() {
                    // one reply split over several messages reads as one
                    Some(last) if last.role == Role::Assistant => {
                        last.text.push_str("\n\n");
                        last.text.push_str(&t);
                    }
                    _ => self.entries.push(Entry { role: Role::Assistant, text: t }),
                },
                Event::Tool { name, summary } => {
                    let text = if summary.is_empty() { name } else { format!("{name}: {summary}") };
                    self.entries.push(Entry { role: Role::Tool, text });
                }
                Event::Done { error } => {
                    if let Some(e) = error {
                        self.entries.push(Entry { role: Role::Notice, text: e });
                    }
                    done = true;
                }
            }
        }
        done
    }

    /// Starts a new conversation.
    pub fn clear(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut run) = self.run.take() {
            run.stop();
        }
        self.entries.clear();
        self.session = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_resumes_its_session_and_reaches_filmcrafts_server() {
        let cli = Path::new("/opt/filmcraft/filmcraft-cli");
        let first = args("corta aqui", None, cli);
        assert!(!first.contains(&"--resume".to_string()), "the first message starts a session");
        let next = args("e agora?", Some("abc"), cli);
        let at = next.iter().position(|a| a == "--resume").expect("later messages resume it");
        assert_eq!(next[at + 1], "abc");
        let config: Value = serde_json::from_str(&next[next.iter().position(|a| a == "--mcp-config").unwrap() + 1]).unwrap();
        assert_eq!(config["mcpServers"][MCP_SERVER]["command"], json!(cli.to_string_lossy()));
        assert!(next.contains(&format!("mcp__{MCP_SERVER}")), "FilmCraft's tools run without a prompt the panel can't answer");
    }

    #[test]
    fn the_stream_gives_session_text_tools_and_the_end() {
        let lines = [
            r#"{"type":"system","subtype":"init","session_id":"s1","tools":[]}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Vou cortar."},{"type":"tool_use","name":"mcp__filmcraft__command_run","input":{"command":"sequence.addEdit","params":{}}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Pronto."}]}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"Pronto.","session_id":"s1"}"#,
            "not json",
        ];
        let mut a = Assistant::default();
        let mut done = false;
        for l in lines {
            done |= a.apply(parse_line(l));
        }
        assert!(done);
        assert_eq!(a.session.as_deref(), Some("s1"));
        assert_eq!(a.entries[0], Entry { role: Role::Assistant, text: "Vou cortar.".into() });
        assert_eq!(a.entries[1], Entry { role: Role::Tool, text: "command_run: sequence.addEdit".into() });
        assert_eq!(a.entries[2].text, "Pronto.");
        assert_eq!(a.entries.len(), 3, "a successful end adds no notice");
    }

    #[test]
    fn a_failed_turn_says_why() {
        let events = parse_line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Not logged in"}"#);
        assert_eq!(events, vec![Event::Done { error: Some("Not logged in".into()) }]);
    }
}
