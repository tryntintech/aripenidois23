//! More built-in title templates: original FilmCraft designs for titles, intros, lower thirds,
//! captions and end screens, several made for dubbing videos (voice actor and character, dubbing
//! cast credits). Designed at 1920×1080 with the bundled fonts (Inter, Noto Serif, JetBrains Mono).
//!
//! Animated ones use plain keyframes on position, scale and opacity, so they can be retimed or
//! edited like any other graphic.

use filmcraft_geom::Vec2;
use filmcraft_time::{TICKS_PER_SECOND, Tick};

use super::{GraphicsTemplate, TemplateControl, builtin, ctl, pin, rgb, set, shape, slider, text};
use crate::effect::EffectInstance;
use crate::graphic_design::{Roll, RollMode};
use crate::keyframe::{Interpolation, Keyframe, Param, ParamValue};

const WHITE: u32 = 0xffffff;
const INK: u32 = 0x0f172a;

fn secs(s: f64) -> Tick {
    Tick((s * TICKS_PER_SECOND as f64).round() as i64)
}

/// Keyframes `(seconds, value)` on one parameter.
fn keys(e: &mut EffectInstance, param: &str, k: &[(f64, ParamValue)], interp: Interpolation) {
    let keyframes: Vec<Keyframe> = k.iter().map(|(t, v)| Keyframe { interp, ..Keyframe::new(secs(*t), v.clone()) }).collect();
    let Some(value) = keyframes.first().map(|k| k.value.clone()) else { return };
    e.params.insert(param.to_string(), Param { value, keyframes });
}

fn f(x: f64) -> ParamValue {
    ParamValue::Float(x)
}

fn at(x: f64, y: f64) -> ParamValue {
    ParamValue::Vec2(Vec2::new(x, y))
}

/// Fades in over `d` seconds from `t0`, and out over the last `d` seconds before `end`.
fn fade(e: &mut EffectInstance, t0: f64, d: f64, end: f64) {
    keys(e, "opacity", &[(t0, f(0.0)), (t0 + d, f(100.0)), (end - d, f(100.0)), (end, f(0.0))], Interpolation::EaseOut);
}

/// Slides from `from` to `to` between `t0` and `t1`, easing out.
fn slide(e: &mut EffectInstance, from: (f64, f64), to: (f64, f64), t0: f64, t1: f64) {
    keys(e, "position", &[(t0, at(from.0, from.1)), (t1, at(to.0, to.1))], Interpolation::EaseOut);
}

fn centred(mut e: EffectInstance) -> EffectInstance {
    set(&mut e, "align", ParamValue::Choice(1));
    e
}

fn font(mut e: EffectInstance, family: &str, style: &str) -> EffectInstance {
    set(&mut e, "font", ParamValue::Text(family.into()));
    set(&mut e, "font_style", ParamValue::Text(style.into()));
    e
}

fn color(mut e: EffectInstance, c: u32) -> EffectInstance {
    set(&mut e, "fill_color", rgb(c));
    e
}

fn tracking(mut e: EffectInstance, t: f64) -> EffectInstance {
    set(&mut e, "tracking", f(t));
    e
}

fn drop_shadow(mut e: EffectInstance, distance: f64, blur: f64, opacity: f64) -> EffectInstance {
    set(&mut e, "shadow", ParamValue::Bool(true));
    set(&mut e, "shadow_distance", f(distance));
    set(&mut e, "shadow_blur", f(blur));
    set(&mut e, "shadow_opacity", f(opacity));
    e
}

fn stroke(mut e: EffectInstance, c: u32, width: f64) -> EffectInstance {
    set(&mut e, "stroke", ParamValue::Bool(true));
    set(&mut e, "stroke_color", rgb(c));
    set(&mut e, "stroke_width", f(width));
    e
}

/// A text background box.
fn boxed(mut e: EffectInstance, c: u32, opacity: f64, padding: f64, radius: f64) -> EffectInstance {
    set(&mut e, "background", ParamValue::Bool(true));
    set(&mut e, "background_color", rgb(c));
    set(&mut e, "background_opacity", f(opacity));
    set(&mut e, "background_size", f(padding));
    set(&mut e, "background_radius", f(radius));
    e
}

fn rounded(mut e: EffectInstance, r: f64) -> EffectInstance {
    set(&mut e, "corner_radius", f(r));
    e
}

fn t(id: &str, name: &str, category: &str, description: &str, seconds: i64, layers: Vec<EffectInstance>, controls: Vec<TemplateControl>) -> GraphicsTemplate {
    builtin(id, name, category, description, seconds, layers, controls)
}

/// The templates, in the order the library lists them.
pub(super) fn templates() -> Vec<GraphicsTemplate> {
    let mut v = Vec::new();

    // ------------------------------------------------------------------ titles
    // Outlined: hollow letters with a thick outline.
    {
        let mut title = centred(stroke(tracking(text(1, "Title", "SEU TÍTULO", (960.0, 580.0), 180.0, "Bold"), 20.0), WHITE, 6.0));
        set(&mut title, "fill", ParamValue::Bool(false));
        v.push(t(
            "title-outline",
            "Title – Outline",
            "Titles",
            "Big hollow letters drawn only by their outline.",
            5,
            vec![drop_shadow(title, 6.0, 20.0, 50.0)],
            vec![
                ctl("title", "Title", 1, "text"),
                ctl("line_color", "Line Color", 1, "stroke_color"),
                slider("line_width", "Line Width", 1, "stroke_width", 1.0, 30.0),
                slider("title_size", "Title Size", 1, "size", 40.0, 300.0),
            ],
        ));
    }
    // Shadowed: a heavy title with a hard offset shadow.
    {
        let mut title = centred(color(text(1, "Title", "Título com sombra", (960.0, 570.0), 150.0, "Bold"), 0xfde047));
        title = drop_shadow(title, 14.0, 0.0, 100.0);
        set(&mut title, "shadow_color", rgb(0x7c2d12));
        v.push(t(
            "title-hard-shadow",
            "Title – Hard Shadow",
            "Titles",
            "A heavy title with a solid offset shadow, poster style.",
            5,
            vec![title],
            vec![
                ctl("title", "Title", 1, "text"),
                ctl("text_color", "Text Color", 1, "fill_color"),
                ctl("shadow_color", "Shadow Color", 1, "shadow_color"),
                slider("shadow_distance", "Shadow Distance", 1, "shadow_distance", 0.0, 60.0),
            ],
        ));
    }
    // Gradient: letters filled with a two-colour ramp.
    {
        let mut title = centred(tracking(text(1, "Title", "GRADIENTE", (960.0, 580.0), 190.0, "Bold"), 30.0));
        set(&mut title, "fill_kind", ParamValue::Choice(1));
        set(&mut title, "gradient_start", rgb(0xf472b6));
        set(&mut title, "gradient_end", rgb(0x6366f1));
        set(&mut title, "gradient_angle", f(0.0));
        v.push(t(
            "title-gradient",
            "Title – Gradient",
            "Titles",
            "A bold title filled with a colour ramp.",
            5,
            vec![drop_shadow(title, 8.0, 30.0, 45.0)],
            vec![
                ctl("title", "Title", 1, "text"),
                ctl("start", "Start Color", 1, "gradient_start"),
                ctl("end", "End Color", 1, "gradient_end"),
                ctl("angle", "Gradient Angle", 1, "gradient_angle"),
            ],
        ));
    }
    // Glow: white letters with a coloured halo.
    {
        let mut title = centred(tracking(text(1, "Title", "NEON", (960.0, 590.0), 210.0, "SemiBold"), 60.0));
        title = stroke(title, 0xec4899, 4.0);
        set(&mut title, "shadow", ParamValue::Bool(true));
        set(&mut title, "shadow_color", rgb(0xec4899));
        set(&mut title, "shadow_distance", f(0.0));
        set(&mut title, "shadow_size", f(6.0));
        set(&mut title, "shadow_blur", f(60.0));
        set(&mut title, "shadow_opacity", f(100.0));
        keys(
            &mut title,
            "opacity",
            &[(0.0, f(0.0)), (0.15, f(100.0)), (0.25, f(40.0)), (0.35, f(100.0)), (0.45, f(70.0)), (0.6, f(100.0))],
            Interpolation::Linear,
        );
        v.push(t(
            "title-glow",
            "Title – Glow",
            "Titles",
            "White letters with a coloured glow that flickers on, like a lit sign.",
            5,
            vec![title],
            vec![ctl("title", "Title", 1, "text"), ctl("glow_color", "Glow Color", 1, "shadow_color"), ctl("line_color", "Line Color", 1, "stroke_color")],
        ));
    }
    // Between rules: a title framed by two thin lines that match its width.
    {
        let title = centred(tracking(text(1, "Title", "CAPÍTULO 1", (960.0, 575.0), 110.0, "SemiBold"), 160.0));
        let mut top = shape(2, "Top Rule", 0, (960.0, 470.0), (600.0, 4.0), WHITE);
        pin(&mut top, 1, [true, false, true, false], [-40.0, 0.0, 40.0, 0.0]);
        let mut bottom = shape(3, "Bottom Rule", 0, (960.0, 620.0), (600.0, 4.0), WHITE);
        pin(&mut bottom, 1, [true, false, true, false], [-40.0, 0.0, 40.0, 0.0]);
        let mut sub = centred(color(tracking(text(4, "Subtitle", "o começo", (960.0, 690.0), 44.0, "Italic"), 40.0), 0xe2e8f0));
        fade(&mut sub, 0.4, 0.6, 5.0);
        v.push(t(
            "title-between-rules",
            "Title – Between Rules",
            "Titles",
            "A spaced-out title between two lines that always match its width, with a subtitle.",
            5,
            vec![title, top, bottom, sub],
            vec![
                ctl("title", "Title", 1, "text"),
                ctl("subtitle", "Subtitle", 4, "text"),
                ctl("rule_color", "Rule Color", 2, "fill_color"),
                ctl("title_color", "Title Color", 1, "fill_color"),
            ],
        ));
    }
    // Quote: a quotation in a serif face with the author under it.
    {
        let mark = centred(color(font(text(1, "Quote Mark", "“", (960.0, 420.0), 260.0, "Regular"), "Noto Serif", "Regular"), 0xfbbf24));
        let mut quote = centred(font(text(2, "Quote", "A voz certa dá vida\nao personagem.", (960.0, 540.0), 76.0, "Regular"), "Noto Serif", "Regular"));
        set(&mut quote, "leading", f(16.0));
        let mut author = centred(color(tracking(text(3, "Author", "— NOME DO AUTOR", (960.0, 760.0), 38.0, "Medium"), 120.0), 0xcbd5e1));
        fade(&mut author, 0.5, 0.6, 6.0);
        v.push(t(
            "title-quote",
            "Title – Quote",
            "Titles",
            "A quotation in a serif face under a large quote mark, with its author.",
            6,
            vec![mark, quote, author],
            vec![
                ctl("quote", "Quote", 2, "text"),
                ctl("author", "Author", 3, "text"),
                ctl("mark_color", "Quote Mark Color", 1, "fill_color"),
                ctl("text_color", "Text Color", 2, "fill_color"),
            ],
        ));
    }
    // Banner: a title on a full-width band.
    {
        let mut band = shape(1, "Band", 0, (960.0, 540.0), (1920.0, 230.0), 0xdc2626);
        set(&mut band, "opacity", f(95.0));
        keys(&mut band, "scale_width", &[(0.0, f(0.0)), (0.45, f(100.0))], Interpolation::EaseOut);
        set(&mut band, "uniform_scale", ParamValue::Bool(false));
        let mut title = centred(tracking(text(2, "Title", "AGORA AO VIVO", (960.0, 580.0), 120.0, "Bold"), 40.0));
        fade(&mut title, 0.3, 0.3, 5.0);
        v.push(t(
            "title-banner",
            "Title – Banner",
            "Titles",
            "A title on a band across the whole frame that opens from the middle.",
            5,
            vec![band, title],
            vec![ctl("title", "Title", 2, "text"), ctl("band_color", "Band Color", 1, "fill_color"), ctl("title_color", "Title Color", 2, "fill_color")],
        ));
    }

    // ------------------------------------------------------------------ intros
    // Countdown: 3, 2, 1 in a ring, each number popping in.
    {
        let mut ring = shape(1, "Ring", 1, (960.0, 540.0), (420.0, 420.0), WHITE);
        set(&mut ring, "fill", ParamValue::Bool(false));
        ring = stroke(ring, WHITE, 12.0);
        let mut num = centred(text(2, "Number", "3", (960.0, 625.0), 240.0, "Bold"));
        let n = |s: &str| ParamValue::Text(s.into());
        keys(&mut num, "text", &[(0.0, n("3")), (1.0, n("2")), (2.0, n("1"))], Interpolation::Hold);
        set(&mut num, "anchor", ParamValue::Vec2(Vec2::new(0.0, -85.0)));
        set(&mut num, "position", at(960.0, 540.0));
        let mut pops = Vec::new();
        for s in 0..3 {
            let s = f64::from(s);
            pops.extend([(s, f(140.0)), (s + 0.25, f(100.0)), (s + 0.9, f(92.0))]);
        }
        keys(&mut num, "scale", &pops, Interpolation::EaseOut);
        v.push(t(
            "intro-countdown",
            "Intro – Countdown",
            "Intros",
            "Three, two, one inside a ring, each number popping in; place it before the video starts.",
            3,
            vec![ring, num],
            vec![ctl("ring_color", "Ring Color", 1, "stroke_color"), ctl("number_color", "Number Color", 2, "fill_color")],
        ));
    }
    // Slide in: the title slides in from the left, the subtitle fades in after it.
    {
        let mut title = color(tracking(text(1, "Title", "Episódio 1", (160.0, 560.0), 140.0, "Bold"), 10.0), WHITE);
        slide(&mut title, (-900.0, 560.0), (160.0, 560.0), 0.0, 0.7);
        title = drop_shadow(title, 6.0, 24.0, 55.0);
        let mut accent = shape(2, "Accent", 0, (130.0, 520.0), (12.0, 190.0), 0x22d3ee);
        keys(&mut accent, "scale", &[(0.0, f(0.0)), (0.3, f(100.0))], Interpolation::EaseOut);
        let mut sub = color(text(3, "Subtitle", "O primeiro dia", (166.0, 640.0), 54.0, "Medium"), 0xcbd5e1);
        fade(&mut sub, 0.7, 0.5, 6.0);
        sub = drop_shadow(sub, 4.0, 16.0, 55.0);
        v.push(t(
            "intro-slide-in",
            "Intro – Slide In",
            "Intros",
            "A title that slides in from the left beside an accent bar, then its subtitle fades in.",
            6,
            vec![accent, title, sub],
            vec![
                ctl("title", "Title", 1, "text"),
                ctl("subtitle", "Subtitle", 3, "text"),
                ctl("accent", "Accent Color", 2, "fill_color"),
                ctl("font", "Font", 1, "font"),
            ],
        ));
    }
    // Zoom out: the title starts huge and settles, fading in.
    {
        let mut title = centred(tracking(text(1, "Title", "GRANDE ESTREIA", (960.0, 580.0), 140.0, "Bold"), 80.0));
        set(&mut title, "anchor", ParamValue::Vec2(Vec2::new(0.0, -50.0)));
        set(&mut title, "position", at(960.0, 530.0));
        keys(&mut title, "scale", &[(0.0, f(260.0)), (1.2, f(100.0)), (6.0, f(92.0))], Interpolation::EaseOut);
        fade(&mut title, 0.0, 0.8, 6.0);
        v.push(t(
            "intro-zoom",
            "Intro – Zoom",
            "Intros",
            "A wide-spaced title that comes in large and settles into place, cinema style.",
            6,
            vec![drop_shadow(title, 0.0, 40.0, 60.0)],
            vec![ctl("title", "Title", 1, "text"), ctl("title_color", "Title Color", 1, "fill_color"), ctl("font", "Font", 1, "font")],
        ));
    }
    // Split: two lines that meet in the middle from opposite sides.
    {
        let mut top = centred(tracking(text(1, "Top Line", "DUBLAGEM", (960.0, 520.0), 130.0, "Bold"), 40.0));
        slide(&mut top, (-700.0, 520.0), (960.0, 520.0), 0.0, 0.8);
        let mut bottom = centred(color(tracking(text(2, "Bottom Line", "BRASILEIRA", (960.0, 650.0), 130.0, "Bold"), 40.0), 0x22c55e));
        slide(&mut bottom, (2620.0, 650.0), (960.0, 650.0), 0.15, 0.95);
        v.push(t(
            "intro-split",
            "Intro – Split",
            "Intros",
            "Two lines that slide in from opposite sides and meet in the middle.",
            5,
            vec![drop_shadow(top, 6.0, 20.0, 55.0), drop_shadow(bottom, 6.0, 20.0, 55.0)],
            vec![
                ctl("top", "Top Line", 1, "text"),
                ctl("bottom", "Bottom Line", 2, "text"),
                ctl("top_color", "Top Color", 1, "fill_color"),
                ctl("bottom_color", "Bottom Color", 2, "fill_color"),
            ],
        ));
    }

    // ------------------------------------------------------------------ lower thirds
    // Voice actor: who voices whom, for dubbing videos.
    {
        let mut card = rounded(shape(1, "Card", 0, (420.0, 900.0), (600.0, 150.0), INK), 18.0);
        set(&mut card, "opacity", f(90.0));
        pin(&mut card, 3, [true, true, true, true], [-36.0, -26.0, 60.0, 72.0]);
        let mut mic = shape(2, "Accent", 0, (150.0, 900.0), (10.0, 110.0), 0xf59e0b);
        pin(&mut mic, 1, [true, true, false, true], [18.0, 20.0, 0.0, -20.0]);
        let mut actor = color(text(3, "Voice Actor", "Nome do Dublador", (170.0, 905.0), 58.0, "Bold"), WHITE);
        slide(&mut actor, (-500.0, 905.0), (170.0, 905.0), 0.0, 0.5);
        let mut role = color(tracking(text(4, "Character", "voz de NOME DO PERSONAGEM", (172.0, 960.0), 32.0, "Medium"), 30.0), 0xfbbf24);
        pin(&mut role, 3, [true, false, false, false], [2.0, 0.0, 0.0, 0.0]);
        fade(&mut role, 0.4, 0.4, 6.0);
        v.push(t(
            "lower-third-voice-actor",
            "Lower Third – Voice Actor",
            "Lower Thirds",
            "The voice actor's name over the character they voice, on a dark card that fits the name.",
            6,
            vec![card, mic, actor, role],
            vec![
                ctl("actor", "Voice Actor", 3, "text"),
                ctl("character", "Character", 4, "text"),
                ctl("card_color", "Card Color", 1, "fill_color"),
                ctl("accent", "Accent Color", 2, "fill_color"),
            ],
        ));
    }
    // Two tone: name and role on two stacked bars of different colours.
    {
        let mut name = color(text(1, "Name", "Maria Souza", (150.0, 900.0), 56.0, "Bold"), WHITE);
        name = boxed(name, 0x2563eb, 100.0, 18.0, 0.0);
        slide(&mut name, (-500.0, 900.0), (150.0, 900.0), 0.0, 0.45);
        let mut role = color(text(2, "Role", "Diretora de Dublagem", (150.0, 972.0), 36.0, "Medium"), INK);
        role = boxed(role, WHITE, 100.0, 14.0, 0.0);
        slide(&mut role, (-500.0, 972.0), (150.0, 972.0), 0.15, 0.6);
        v.push(t(
            "lower-third-two-tone",
            "Lower Third – Two Tone",
            "Lower Thirds",
            "Name and role on two stacked bars of different colours that slide in one after the other.",
            6,
            vec![name, role],
            vec![
                ctl("name", "Name", 1, "text"),
                ctl("role", "Role", 2, "text"),
                ctl("name_bar", "Name Bar Color", 1, "background_color"),
                ctl("role_bar", "Role Bar Color", 2, "background_color"),
            ],
        ));
    }
    // Pill: a name in a rounded pill with a coloured dot.
    {
        let mut pill = rounded(shape(1, "Pill", 0, (400.0, 960.0), (420.0, 84.0), WHITE), 42.0);
        pin(&mut pill, 3, [true, true, true, true], [-78.0, -22.0, 34.0, 22.0]);
        let mut dot = shape(2, "Dot", 1, (180.0, 960.0), (30.0, 30.0), 0xef4444);
        pin(&mut dot, 3, [true, false, false, false], [-48.0, 0.0, 0.0, 0.0]);
        let name = color(text(3, "Name", "@seucanal", (200.0, 977.0), 46.0, "SemiBold"), INK);
        let mut layers = vec![pill, dot, name];
        for l in &mut layers {
            fade(l, 0.0, 0.4, 5.0);
        }
        v.push(t(
            "lower-third-pill",
            "Lower Third – Pill",
            "Lower Thirds",
            "A handle or name in a rounded pill with a coloured dot; the pill fits the text.",
            5,
            layers,
            vec![ctl("name", "Name", 3, "text"), ctl("pill_color", "Pill Color", 1, "fill_color"), ctl("dot_color", "Dot Color", 2, "fill_color")],
        ));
    }

    // ------------------------------------------------------------------ captions
    // Caption on a translucent box.
    {
        let line = centred(boxed(color(text(1, "Caption", "Legenda com fundo", (960.0, 985.0), 52.0, "Medium"), WHITE), 0x000000, 70.0, 16.0, 8.0));
        v.push(t(
            "caption-boxed",
            "Caption – Boxed",
            "Captions",
            "A line of dialogue near the bottom on a translucent dark box.",
            4,
            vec![line],
            vec![
                ctl("text", "Text", 1, "text"),
                ctl("text_color", "Text Color", 1, "fill_color"),
                ctl("box_color", "Box Color", 1, "background_color"),
                slider("box_opacity", "Box Opacity", 1, "background_opacity", 0.0, 100.0),
            ],
        ));
    }
    // Caption with an outline, readable on any picture.
    {
        let line = centred(stroke(color(text(1, "Caption", "Legenda com contorno", (960.0, 990.0), 58.0, "Bold"), 0xfef08a), 0x000000, 7.0));
        v.push(t(
            "caption-outlined",
            "Caption – Outlined",
            "Captions",
            "Bold yellow dialogue with a black outline, readable on any picture.",
            4,
            vec![line],
            vec![ctl("text", "Text", 1, "text"), ctl("text_color", "Text Color", 1, "fill_color"), ctl("line_color", "Line Color", 1, "stroke_color")],
        ));
    }
    // Time code style label in a monospaced face.
    {
        let label = boxed(color(text(1, "Label", "00:12:04 · CENA 3", (80.0, 110.0), 40.0, "Regular"), 0x4ade80), 0x000000, 75.0, 12.0, 4.0);
        v.push(t(
            "caption-timecode",
            "Caption – Time Code",
            "Captions",
            "A small monospaced label in a corner, for times, scenes or notes.",
            4,
            vec![font(label, "JetBrains Mono", "Regular")],
            vec![ctl("text", "Text", 1, "text"), ctl("text_color", "Text Color", 1, "fill_color"), ctl("position", "Position", 1, "position")],
        ));
    }

    // ------------------------------------------------------------------ end screens and credits
    // Dubbing cast: character and voice actor in two columns, rolling.
    {
        let heading = centred(color(tracking(text(1, "Heading", "ELENCO DE DUBLAGEM", (960.0, 160.0), 64.0, "Bold"), 120.0), 0xfbbf24));
        let characters = "Personagem 1\nPersonagem 2\nPersonagem 3\nPersonagem 4\nPersonagem 5";
        let actors = "Dublador 1\nDubladora 2\nDublador 3\nDubladora 4\nDublador 5";
        let mut left = color(text(2, "Characters", characters, (920.0, 300.0), 46.0, "Regular"), 0xcbd5e1);
        set(&mut left, "align", ParamValue::Choice(2));
        set(&mut left, "leading", f(18.0));
        let mut right = text(3, "Voice Actors", actors, (1000.0, 300.0), 46.0, "SemiBold");
        set(&mut right, "leading", f(18.0));
        let mut studio = centred(color(text(4, "Studio", "Estúdio de dublagem · Direção: Nome", (960.0, 760.0), 36.0, "Italic"), 0x94a3b8));
        set(&mut studio, "position", at(960.0, 760.0));
        let mut tpl = t(
            "credits-dubbing-cast",
            "End Credits – Dubbing Cast",
            "End Credits",
            "Characters on the left and their voice actors on the right, rolling up the frame; one line per role.",
            12,
            vec![heading, left, right, studio],
            vec![
                ctl("heading", "Heading", 1, "text"),
                ctl("characters", "Characters", 2, "text"),
                ctl("actors", "Voice Actors", 3, "text"),
                ctl("studio", "Studio", 4, "text"),
                ctl("heading_color", "Heading Color", 1, "fill_color"),
            ],
        );
        tpl.graphic.roll = Roll { mode: RollMode::Roll, start_off_screen: true, end_off_screen: true, ..Default::default() };
        v.push(tpl);
    }
    // Thanks for watching, with a subscribe button.
    {
        let mut thanks = centred(tracking(text(1, "Message", "Obrigado por assistir!", (960.0, 470.0), 110.0, "Bold"), 10.0));
        fade(&mut thanks, 0.0, 0.6, 8.0);
        thanks = drop_shadow(thanks, 6.0, 24.0, 55.0);
        let mut button = rounded(shape(2, "Button", 0, (960.0, 640.0), (520.0, 120.0), 0xdc2626), 60.0);
        pin(&mut button, 3, [true, true, true, true], [-60.0, -38.0, 60.0, 24.0]);
        let mut words = centred(tracking(text(3, "Button Text", "INSCREVA-SE", (960.0, 662.0), 56.0, "Bold"), 30.0));
        keys(&mut words, "scale", &[(0.5, f(0.0)), (0.8, f(112.0)), (1.0, f(100.0))], Interpolation::EaseOut);
        set(&mut words, "anchor", ParamValue::Vec2(Vec2::new(0.0, -20.0)));
        set(&mut words, "position", at(960.0, 642.0));
        let mut handle = centred(color(text(4, "Channel", "@seucanal", (960.0, 800.0), 44.0, "Medium"), 0xcbd5e1));
        fade(&mut handle, 1.0, 0.6, 8.0);
        v.push(t(
            "end-screen-thanks",
            "End Screen – Thanks",
            "End Credits",
            "A thank-you message over a subscribe button that pops in, with the channel's name.",
            8,
            vec![thanks, button, words, handle],
            vec![
                ctl("message", "Message", 1, "text"),
                ctl("button_text", "Button Text", 3, "text"),
                ctl("channel", "Channel", 4, "text"),
                ctl("button_color", "Button Color", 2, "fill_color"),
            ],
        ));
    }
    v
}
