//! Built-in stickers: original FilmCraft drawings (faces, hearts, comic bursts, speech bubbles,
//! arrows, marks, badges) made of shape and text layers, so they stay sharp at any size and every
//! colour is editable. They are graphics templates in the "Stickers" category: Essential Graphics ▸
//! Browse lists them with the other templates, and `graphics.template.apply` places one.
//!
//! Every layer of a sticker sits at the same position (the sticker's centre) with its outline in
//! points around it, so the scale, rotation and position keyframes that animate a sticker move all
//! of its layers together.

use std::f64::consts::{PI, TAU};

use filmcraft_geom::Vec2;
use filmcraft_time::{TICKS_PER_SECOND, Tick};

use super::{GraphicsTemplate, builtin, ctl, rgb, set, shape, text};
use crate::effect::EffectInstance;
use crate::keyframe::{Interpolation, Keyframe, Param, ParamValue};

const CATEGORY: &str = "Stickers";
/// The sticker's centre on the 1920×1080 design canvas.
const CENTRE: (f64, f64) = (960.0, 540.0);
const SECONDS: i64 = 4;

type Pts = Vec<[f32; 2]>;

fn pt(x: f64, y: f64) -> [f32; 2] {
    [x as f32, y as f32]
}

/// An ellipse centred on (`cx`, `cy`).
fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Pts {
    let n = 64;
    (0..n).map(|i| TAU * f64::from(i) / f64::from(n)).map(|a| pt(cx + rx * a.cos(), cy + ry * a.sin())).collect()
}

fn circle(cx: f64, cy: f64, r: f64) -> Pts {
    ellipse(cx, cy, r, r)
}

/// A band `width` wide along a circle of radius `r` from angle `a0` to `a1` (radians, clockwise on
/// screen from +x), with round caps: smiles, closed eyes and rings.
fn arc_band(cx: f64, cy: f64, r: f64, width: f64, a0: f64, a1: f64) -> Pts {
    let (n, caps) = (48, 12);
    let h = width / 2.0;
    let dir = if a1 >= a0 { 1.0 } else { -1.0 };
    let on = |a: f64, rr: f64| pt(cx + rr * a.cos(), cy + rr * a.sin());
    let angle = |i: i32| a0 + (a1 - a0) * f64::from(i) / f64::from(n);
    // a half circle around the centre line's point at `a`, starting `from` (+1 outside, -1 inside)
    let cap = |a: f64, from: f64, forward: f64| {
        let (u, t) = ((a.cos(), a.sin()), (-a.sin() * dir * forward, a.cos() * dir * forward));
        let (ex, ey) = (cx + r * a.cos(), cy + r * a.sin());
        (1..caps)
            .map(move |i| {
                let phi = PI * f64::from(i) / f64::from(caps);
                let (k, l) = (from * phi.cos(), phi.sin());
                pt(ex + h * (u.0 * k + t.0 * l), ey + h * (u.1 * k + t.1 * l))
            })
            .collect::<Pts>()
    };
    let mut v: Pts = (0..=n).map(|i| on(angle(i), r + h)).collect();
    v.extend(cap(a1, 1.0, 1.0));
    v.extend((0..=n).rev().map(|i| on(angle(i), r - h)));
    v.extend(cap(a0, -1.0, -1.0));
    v
}

/// A heart `s` pixels wide centred on (`cx`, `cy`).
fn heart(cx: f64, cy: f64, s: f64) -> Pts {
    let k = s / 34.0;
    let n = 96;
    (0..n)
        .map(|i| TAU * f64::from(i) / f64::from(n))
        .map(|t| {
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            pt(cx + k * x, cy - k * (y + 2.5))
        })
        .collect()
}

/// A star with `n` points, outer and inner radius, first point straight up.
fn star(cx: f64, cy: f64, outer: f64, inner: f64, n: u32) -> Pts {
    (0..2 * n)
        .map(|i| {
            let a = PI * f64::from(i) / f64::from(n) - PI / 2.0;
            let r = if i % 2 == 0 { outer } else { inner };
            pt(cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// A comic burst: a star whose points have uneven lengths, so it looks drawn by hand.
fn burst(cx: f64, cy: f64, r: f64) -> Pts {
    const SPIKES: [f64; 14] = [1.0, 0.86, 1.08, 0.9, 1.0, 0.82, 1.1, 0.92, 0.98, 0.84, 1.06, 0.88, 1.02, 0.9];
    let n = SPIKES.len();
    (0..2 * n)
        .map(|i| {
            let a = PI * i as f64 / n as f64 - PI / 2.0;
            let rr = if i % 2 == 0 { r * SPIKES[i / 2] } else { r * 0.66 };
            pt(cx + rr * a.cos(), cy + rr * 0.78 * a.sin())
        })
        .collect()
}

/// A rounded rectangle centred on (`cx`, `cy`).
fn round_rect(cx: f64, cy: f64, w: f64, h: f64, r: f64) -> Pts {
    let (hw, hh) = (w / 2.0, h / 2.0);
    let r = r.min(hw).min(hh);
    let corners = [(hw - r, hh - r, 0.0), (-hw + r, hh - r, PI / 2.0), (-hw + r, -hh + r, PI), (hw - r, -hh + r, 1.5 * PI)];
    let mut v = Pts::new();
    for (x, y, a0) in corners {
        for i in 0..=8 {
            let a = a0 + PI / 2.0 * f64::from(i) / 8.0;
            v.push(pt(cx + x + r * a.cos(), cy + y + r * a.sin()));
        }
    }
    v
}

/// Offsets a list of (x, y) by the given centre.
fn poly(cx: f64, cy: f64, p: &[(f64, f64)]) -> Pts {
    p.iter().map(|&(x, y)| pt(cx + x, cy + y)).collect()
}

/// The size box of an outline (shape layers keep one; pins resize by it).
fn bbox(p: &Pts) -> (f64, f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for q in p {
        (x0, y0, x1, y1) = (x0.min(q[0]), y0.min(q[1]), x1.max(q[0]), y1.max(q[1]));
    }
    // whole pixels: the box is only a size hint, and whole numbers survive a save exactly
    (f64::from((x1 - x0).max(1.0)).round(), f64::from((y1 - y0).max(1.0)).round())
}

/// A path layer at the sticker's centre.
fn path(uid: u64, name: &str, points: Pts, color: u32) -> EffectInstance {
    let mut e = shape(uid, name, 3, CENTRE, bbox(&points), color);
    set(&mut e, "points", ParamValue::Curve(points));
    e
}

fn outline(mut e: EffectInstance, color: u32, width: f64) -> EffectInstance {
    set(&mut e, "stroke", ParamValue::Bool(true));
    set(&mut e, "stroke_color", rgb(color));
    set(&mut e, "stroke_width", ParamValue::Float(width));
    e
}

fn hollow(mut e: EffectInstance, color: u32, width: f64) -> EffectInstance {
    set(&mut e, "fill", ParamValue::Bool(false));
    outline(e, color, width)
}

fn shadow(mut e: EffectInstance) -> EffectInstance {
    set(&mut e, "shadow", ParamValue::Bool(true));
    set(&mut e, "shadow_distance", ParamValue::Float(8.0));
    set(&mut e, "shadow_blur", ParamValue::Float(18.0));
    set(&mut e, "shadow_opacity", ParamValue::Float(45.0));
    e
}

/// A centred text layer `dx`, `dy` from the sticker's centre (to the middle of its capitals),
/// turning and scaling about the sticker's centre like the other layers.
fn label(uid: u64, name: &str, s: &str, (dx, dy): (f64, f64), size: f64, color: u32) -> EffectInstance {
    // the baseline sits about a third of the size below the middle of capitals
    let drop = (dy + size * 0.36).round();
    let mut e = text(uid, name, s, CENTRE, size, "Black");
    set(&mut e, "align", ParamValue::Choice(1));
    set(&mut e, "fill_color", rgb(color));
    // layer origin = the baseline's middle; the anchor is the sticker's centre in layer pixels
    set(&mut e, "anchor", ParamValue::Vec2(Vec2::new(-dx, -drop)));
    e
}

fn secs(s: f64) -> Tick {
    Tick((s * TICKS_PER_SECOND as f64).round() as i64)
}

/// Keyframes `(seconds, value)` on `param` of every layer; a position is an offset from the
/// sticker's centre, where every layer sits.
fn animate(layers: &mut [EffectInstance], param: &str, keys: &[(f64, ParamValue)], interp: Interpolation) {
    let value = |v: &ParamValue| match (param, v) {
        ("position", ParamValue::Vec2(d)) => ParamValue::Vec2(Vec2::new(CENTRE.0 + d.x, CENTRE.1 + d.y)),
        _ => v.clone(),
    };
    let keyframes: Vec<Keyframe> = keys.iter().map(|(t, v)| Keyframe { interp, ..Keyframe::new(secs(*t), value(v)) }).collect();
    let Some(first) = keyframes.first().map(|k| k.value.clone()) else { return };
    for l in layers.iter_mut() {
        l.params.insert(param.to_string(), Param { value: first.clone(), keyframes: keyframes.clone() });
    }
}

/// How a sticker moves.
#[derive(Clone, Copy)]
enum Motion {
    /// Grows from nothing with a small overshoot.
    Pop,
    /// Pops in, then beats.
    Pulse,
    /// Pops in, then rocks from side to side.
    Wiggle,
    /// Pops in, then bobs up and down.
    Float,
    /// Slides back and forth along `angle` (degrees, 0 = right).
    Nudge(f64),
    /// Turns slowly while it beats.
    Twinkle,
}

fn pop(layers: &mut [EffectInstance]) {
    let f = ParamValue::Float;
    animate(layers, "scale", &[(0.0, f(0.0)), (0.22, f(118.0)), (0.36, f(94.0)), (0.48, f(100.0))], Interpolation::EaseOut);
}

fn moving(mut layers: Vec<EffectInstance>, motion: Motion) -> Vec<EffectInstance> {
    let f = ParamValue::Float;
    let end = SECONDS as f64;
    match motion {
        Motion::Pop => pop(&mut layers),
        Motion::Pulse => {
            let mut keys = vec![(0.0, f(0.0)), (0.25, f(110.0)), (0.45, f(100.0))];
            let mut t = 0.45;
            while t + 0.7 <= end {
                keys.push((t + 0.18, f(112.0)));
                keys.push((t + 0.35, f(100.0)));
                t += 0.7;
            }
            animate(&mut layers, "scale", &keys, Interpolation::EaseOut);
        }
        Motion::Wiggle => {
            pop(&mut layers);
            let mut keys = vec![(0.0, f(0.0)), (0.5, f(0.0))];
            let (mut t, mut side) = (0.5, 1.0);
            while t + 0.25 <= end {
                t += 0.25;
                keys.push((t, f(7.0 * side)));
                side = -side;
            }
            keys.push((end, f(0.0)));
            animate(&mut layers, "rotation", &keys, Interpolation::EaseOut);
        }
        Motion::Float => {
            pop(&mut layers);
            let v = |y: f64| ParamValue::Vec2(Vec2::new(0.0, y));
            let mut keys = vec![(0.0, v(0.0)), (0.5, v(0.0))];
            let (mut t, mut up) = (0.5, true);
            while t + 0.8 <= end {
                t += 0.8;
                keys.push((t, v(if up { -24.0 } else { 0.0 })));
                up = !up;
            }
            animate(&mut layers, "position", &keys, Interpolation::EaseOut);
        }
        Motion::Nudge(angle) => {
            pop(&mut layers);
            let (dx, dy) = ((angle.to_radians().cos() * 36.0).round(), (angle.to_radians().sin() * 36.0).round());
            let v = |k: f64| ParamValue::Vec2(Vec2::new(dx * k, dy * k));
            let mut keys = vec![(0.0, v(-1.0)), (0.5, v(0.0))];
            let mut t = 0.5;
            while t + 0.6 <= end {
                keys.push((t + 0.3, v(1.0)));
                keys.push((t + 0.6, v(0.0)));
                t += 0.6;
            }
            animate(&mut layers, "position", &keys, Interpolation::EaseOut);
        }
        Motion::Twinkle => {
            let mut keys = vec![(0.0, f(0.0)), (0.3, f(105.0))];
            let mut t = 0.3;
            while t + 0.5 <= end {
                keys.push((t + 0.25, f(82.0)));
                keys.push((t + 0.5, f(105.0)));
                t += 0.5;
            }
            animate(&mut layers, "scale", &keys, Interpolation::EaseOut);
            animate(&mut layers, "rotation", &[(0.0, f(-20.0)), (end, f(40.0))], Interpolation::Linear);
        }
    }
    layers
}

fn sticker(id: &str, name: &str, description: &str, layers: Vec<EffectInstance>, motion: Motion, controls: Vec<super::TemplateControl>) -> GraphicsTemplate {
    let mut t = builtin(&format!("sticker-{id}"), name, CATEGORY, description, SECONDS, moving(layers, motion), controls);
    t.tags.push("sticker".into());
    t
}

// colours
const YELLOW: u32 = 0xfacc15;
const GOLD: u32 = 0xf59e0b;
const INK: u32 = 0x1f2937;
const RED: u32 = 0xef4444;
const PINK: u32 = 0xf472b6;
const WHITE: u32 = 0xffffff;
const BLUE: u32 = 0x38bdf8;
const GREEN: u32 = 0x22c55e;
const ORANGE: u32 = 0xfb923c;
const PURPLE: u32 = 0xa855f7;

fn face_base() -> EffectInstance {
    shadow(outline(path(1, "Face", circle(0.0, 0.0, 170.0), YELLOW), GOLD, 8.0))
}

fn face_controls() -> Vec<super::TemplateControl> {
    vec![ctl("face_color", "Face Color", 1, "fill_color")]
}

/// The stickers, in the order the library lists them.
pub(super) fn templates() -> Vec<GraphicsTemplate> {
    let mut v = Vec::new();

    // ---- faces ----
    v.push(sticker(
        "smile",
        "Sticker – Smile",
        "A round yellow face with a wide smile that pops in.",
        vec![
            face_base(),
            path(2, "Left Eye", ellipse(-58.0, -40.0, 17.0, 30.0), INK),
            path(3, "Right Eye", ellipse(58.0, -40.0, 17.0, 30.0), INK),
            path(4, "Smile", arc_band(0.0, 10.0, 95.0, 20.0, 0.18 * PI, 0.82 * PI), INK),
        ],
        Motion::Pop,
        face_controls(),
    ));
    v.push(sticker(
        "laugh",
        "Sticker – Laughing",
        "A face laughing so hard its eyes close, with two blue tears; it rocks as it laughs.",
        vec![
            face_base(),
            path(2, "Left Eye", arc_band(-60.0, -30.0, 30.0, 14.0, 1.15 * PI, 1.85 * PI), INK),
            path(3, "Right Eye", arc_band(60.0, -30.0, 30.0, 14.0, 1.15 * PI, 1.85 * PI), INK),
            path(4, "Mouth", poly(0.0, 0.0, &mouth_open()), 0x7f1d1d),
            path(5, "Left Tear", poly(-135.0, -10.0, &tear()), BLUE),
            path(6, "Right Tear", poly(135.0, -10.0, &tear_mirrored()), BLUE),
        ],
        Motion::Wiggle,
        face_controls(),
    ));
    v.push(sticker(
        "wink",
        "Sticker – Wink",
        "A smiling face with a wink.",
        vec![
            face_base(),
            path(2, "Open Eye", ellipse(-58.0, -40.0, 17.0, 30.0), INK),
            path(3, "Winking Eye", arc_band(58.0, -10.0, 30.0, 14.0, 1.2 * PI, 1.8 * PI), INK),
            path(4, "Smile", arc_band(0.0, 10.0, 95.0, 20.0, 0.2 * PI, 0.75 * PI), INK),
        ],
        Motion::Wiggle,
        face_controls(),
    ));
    v.push(sticker(
        "in-love",
        "Sticker – In Love",
        "A smiling face with hearts for eyes that beats.",
        vec![
            face_base(),
            path(2, "Left Heart", heart(-60.0, -38.0, 72.0), RED),
            path(3, "Right Heart", heart(60.0, -38.0, 72.0), RED),
            path(4, "Smile", arc_band(0.0, 10.0, 95.0, 20.0, 0.2 * PI, 0.8 * PI), INK),
        ],
        Motion::Pulse,
        face_controls(),
    ));
    v.push(sticker(
        "surprised",
        "Sticker – Surprised",
        "A face with raised eyes and a round open mouth.",
        vec![
            face_base(),
            path(2, "Left Eye", ellipse(-58.0, -50.0, 20.0, 34.0), INK),
            path(3, "Right Eye", ellipse(58.0, -50.0, 20.0, 34.0), INK),
            path(4, "Mouth", ellipse(0.0, 70.0, 36.0, 46.0), 0x7f1d1d),
        ],
        Motion::Pop,
        face_controls(),
    ));

    // ---- hearts and love ----
    v.push(sticker(
        "heart",
        "Sticker – Heart",
        "A red heart with a soft highlight that beats.",
        vec![shadow(path(1, "Heart", heart(0.0, 0.0, 330.0), RED)), path(2, "Highlight", ellipse(-75.0, -70.0, 34.0, 22.0), 0xfecaca)],
        Motion::Pulse,
        vec![ctl("heart_color", "Heart Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "two-hearts",
        "Sticker – Two Hearts",
        "A big heart and a small one, floating.",
        vec![shadow(path(1, "Big Heart", heart(-40.0, 10.0, 280.0), PINK)), shadow(path(2, "Small Heart", heart(130.0, -110.0, 130.0), RED))],
        Motion::Float,
        vec![ctl("big_color", "Big Heart Color", 1, "fill_color"), ctl("small_color", "Small Heart Color", 2, "fill_color")],
    ));
    v.push(sticker(
        "heart-outline",
        "Sticker – Heart Outline",
        "The outline of a heart, for circling something you love.",
        vec![hollow(path(1, "Heart", heart(0.0, 0.0, 340.0), RED), RED, 16.0)],
        Motion::Pulse,
        vec![ctl("line_color", "Line Color", 1, "stroke_color")],
    ));

    // ---- comics ----
    v.push(sticker(
        "pow",
        "Sticker – Pow!",
        "A comic burst with a word in the middle; edit the word.",
        vec![shadow(outline(path(1, "Burst", burst(0.0, 0.0, 250.0), YELLOW), RED, 12.0)), outline(label(2, "Word", "POW!", (0.0, 0.0), 120.0, RED), INK, 6.0)],
        Motion::Wiggle,
        vec![ctl("word", "Word", 2, "text"), ctl("burst_color", "Burst Color", 1, "fill_color"), ctl("word_color", "Word Color", 2, "fill_color")],
    ));
    v.push(sticker(
        "speech",
        "Sticker – Speech Bubble",
        "A white speech bubble with a tail; edit what it says.",
        vec![shadow(outline(path(1, "Bubble", speech_bubble(), WHITE), INK, 8.0)), label(2, "Text", "Olá!", (0.0, -20.0), 96.0, INK)],
        Motion::Pop,
        vec![ctl("text", "Text", 2, "text"), ctl("bubble_color", "Bubble Color", 1, "fill_color"), ctl("text_color", "Text Color", 2, "fill_color")],
    ));
    v.push(sticker(
        "thought",
        "Sticker – Thought Bubble",
        "A cloud-shaped thought bubble trailing small circles; edit the thought.",
        {
            let mut layers = vec![shadow(outline(path(1, "Cloud", cloud(), WHITE), INK, 8.0))];
            layers.push(outline(path(2, "Dot 1", circle(-150.0, 170.0, 26.0), WHITE), INK, 6.0));
            layers.push(outline(path(3, "Dot 2", circle(-200.0, 225.0, 15.0), WHITE), INK, 5.0));
            layers.push(label(4, "Text", "Hmm…", (0.0, -20.0), 90.0, INK));
            layers
        },
        Motion::Float,
        vec![ctl("text", "Text", 4, "text"), ctl("cloud_color", "Cloud Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "bolt",
        "Sticker – Lightning",
        "A lightning bolt with a dark outline.",
        vec![shadow(outline(path(1, "Bolt", poly(0.0, 0.0, &bolt()), YELLOW), INK, 8.0))],
        Motion::Wiggle,
        vec![ctl("bolt_color", "Bolt Color", 1, "fill_color")],
    ));

    // ---- arrows and marks ----
    v.push(sticker(
        "arrow",
        "Sticker – Arrow",
        "A thick arrow that keeps nudging to the right; rotate it to point anywhere.",
        vec![shadow(outline(path(1, "Arrow", poly(0.0, 0.0, &arrow()), RED), WHITE, 8.0))],
        Motion::Nudge(0.0),
        vec![ctl("arrow_color", "Arrow Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "curved-arrow",
        "Sticker – Curved Arrow",
        "An arrow that swings round in an arc.",
        vec![shadow(path(1, "Arrow", curved_arrow(), ORANGE))],
        Motion::Nudge(-45.0),
        vec![ctl("arrow_color", "Arrow Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "check",
        "Sticker – Check Mark",
        "A green tick in a circle.",
        vec![shadow(path(1, "Circle", circle(0.0, 0.0, 160.0), GREEN)), path(2, "Tick", poly(0.0, 0.0, &tick()), WHITE)],
        Motion::Pop,
        vec![ctl("circle_color", "Circle Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "cross",
        "Sticker – Cross",
        "A red cross in a circle.",
        vec![
            shadow(path(1, "Circle", circle(0.0, 0.0, 160.0), RED)),
            path(2, "Bar 1", rotated(&round_rect(0.0, 0.0, 200.0, 44.0, 22.0), 45.0), WHITE),
            path(3, "Bar 2", rotated(&round_rect(0.0, 0.0, 200.0, 44.0, 22.0), -45.0), WHITE),
        ],
        Motion::Wiggle,
        vec![ctl("circle_color", "Circle Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "ring",
        "Sticker – Highlight Ring",
        "A hand-drawn-looking ring to circle something on screen.",
        vec![path(1, "Ring", ring(), RED)],
        Motion::Pulse,
        vec![ctl("ring_color", "Ring Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "exclamation",
        "Sticker – Exclamation",
        "A red badge with an exclamation mark.",
        vec![shadow(outline(path(1, "Badge", circle(0.0, 0.0, 150.0), RED), WHITE, 10.0)), label(2, "Mark", "!", (0.0, 0.0), 220.0, WHITE)],
        Motion::Wiggle,
        vec![ctl("badge_color", "Badge Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "question",
        "Sticker – Question",
        "A blue badge with a question mark.",
        vec![shadow(outline(path(1, "Badge", circle(0.0, 0.0, 150.0), 0x2563eb), WHITE, 10.0)), label(2, "Mark", "?", (0.0, 0.0), 200.0, WHITE)],
        Motion::Wiggle,
        vec![ctl("badge_color", "Badge Color", 1, "fill_color")],
    ));

    // ---- stars and shine ----
    v.push(sticker(
        "star",
        "Sticker – Star",
        "A gold star that twinkles.",
        vec![shadow(outline(path(1, "Star", star(0.0, 0.0, 190.0, 82.0, 5), YELLOW), GOLD, 10.0))],
        Motion::Twinkle,
        vec![ctl("star_color", "Star Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "sparkles",
        "Sticker – Sparkles",
        "Three four-pointed sparkles that twinkle.",
        vec![
            path(1, "Big Sparkle", star(-40.0, 20.0, 150.0, 34.0, 4), WHITE),
            path(2, "Small Sparkle", star(120.0, -110.0, 70.0, 16.0, 4), YELLOW),
            path(3, "Tiny Sparkle", star(130.0, 120.0, 46.0, 11.0, 4), BLUE),
        ],
        Motion::Twinkle,
        vec![ctl("big_color", "Big Sparkle Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "music",
        "Sticker – Music Note",
        "A pair of joined music notes that bob to the beat.",
        vec![
            shadow(path(1, "Stems", poly(0.0, 0.0, &stems()), PURPLE)),
            shadow(path(2, "Left Head", rotated_at(&ellipse(0.0, 0.0, 54.0, 38.0), -20.0, (-90.0, 118.0)), PURPLE)),
            shadow(path(3, "Right Head", rotated_at(&ellipse(0.0, 0.0, 54.0, 38.0), -20.0, (110.0, 78.0)), PURPLE)),
        ],
        Motion::Float,
        vec![
            ctl("stems_color", "Stems Color", 1, "fill_color"),
            ctl("left_color", "Left Head Color", 2, "fill_color"),
            ctl("right_color", "Right Head Color", 3, "fill_color"),
        ],
    ));

    // ---- channel ----
    v.push(sticker(
        "subscribe",
        "Sticker – Subscribe Button",
        "A red button that asks viewers to subscribe; edit its words.",
        vec![
            shadow(path(1, "Button", round_rect(0.0, 0.0, 660.0, 150.0, 38.0), RED)),
            path(2, "Play", poly(-252.0, 0.0, &[(-26.0, -30.0), (34.0, 0.0), (-26.0, 30.0)]), WHITE),
            label(3, "Words", "INSCREVA-SE", (34.0, 0.0), 60.0, WHITE),
        ],
        Motion::Pulse,
        vec![ctl("words", "Words", 3, "text"), ctl("button_color", "Button Color", 1, "fill_color")],
    ));
    v.push(sticker(
        "bell",
        "Sticker – Bell",
        "A notification bell that rings.",
        vec![shadow(outline(path(1, "Bell", bell(), YELLOW), GOLD, 8.0)), path(2, "Clapper", circle(0.0, 150.0, 30.0), GOLD)],
        Motion::Wiggle,
        vec![ctl("bell_color", "Bell Color", 1, "fill_color")],
    ));
    v
}

fn rotated(p: &Pts, degrees: f64) -> Pts {
    let (s, c) = degrees.to_radians().sin_cos();
    p.iter().map(|q| pt(f64::from(q[0]) * c - f64::from(q[1]) * s, f64::from(q[0]) * s + f64::from(q[1]) * c)).collect()
}

fn mouth_open() -> Vec<(f64, f64)> {
    // a wide D-shaped laughing mouth: flat top, round bottom
    let mut v = vec![(-100.0, 20.0)];
    v.extend((0..=24).map(|i| {
        let a = PI * f64::from(i) / 24.0;
        (-100.0 * a.cos(), 20.0 + 95.0 * a.sin())
    }));
    v.push((100.0, 20.0));
    v
}

fn tear() -> Vec<(f64, f64)> {
    let mut v = vec![(0.0, -40.0)];
    v.extend((0..=20).map(|i| {
        let a = PI * f64::from(i) / 20.0;
        (22.0 * a.cos(), 10.0 + 22.0 * a.sin())
    }));
    v
}

fn tear_mirrored() -> Vec<(f64, f64)> {
    tear().into_iter().rev().collect()
}

fn speech_bubble() -> Pts {
    let mut v = round_rect(0.0, -20.0, 420.0, 230.0, 60.0);
    // the tail: break the bottom edge left of centre
    let at = v.iter().position(|p| p[1] >= 94.9 && p[0] < -40.0).unwrap_or(0);
    v.splice(at..at, [pt(-40.0, 95.0), pt(-150.0, 190.0), pt(-100.0, 95.0)]);
    v
}

fn cloud() -> Pts {
    // bumps around an ellipse
    let n = 11;
    let mut v = Pts::new();
    for i in 0..n {
        let a0 = TAU * f64::from(i) / f64::from(n);
        let a1 = TAU * f64::from(i + 1) / f64::from(n);
        for j in 0..=8 {
            let a = a0 + (a1 - a0) * f64::from(j) / 8.0;
            let bump = (PI * f64::from(j) / 8.0).sin() * 26.0;
            v.push(pt((200.0 + bump) * a.cos(), -20.0 + (130.0 + bump) * a.sin()));
        }
    }
    v
}

fn bolt() -> Vec<(f64, f64)> {
    vec![(40.0, -200.0), (-110.0, 20.0), (-5.0, 20.0), (-60.0, 200.0), (115.0, -40.0), (10.0, -40.0), (80.0, -200.0)]
}

fn arrow() -> Vec<(f64, f64)> {
    vec![(-200.0, -40.0), (40.0, -40.0), (40.0, -110.0), (200.0, 0.0), (40.0, 110.0), (40.0, 40.0), (-200.0, 40.0)]
}

fn curved_arrow() -> Pts {
    // a thick arc from the left round over the top, ending in a head pointing down-right
    let (r, w) = (140.0, 48.0);
    let (a0, a1) = (1.05 * PI, 1.8 * PI);
    let n = 40;
    let at = |a: f64, rr: f64| pt(rr * a.cos(), 40.0 + rr * a.sin());
    let mut v: Pts = (0..=n).map(|i| a0 + (a1 - a0) * f64::from(i) / f64::from(n)).map(|a| at(a, r + w / 2.0)).collect();
    // the head, across the end of the arc
    let (c, s) = (a1.cos(), a1.sin());
    let (ex, ey) = (r * c, 40.0 + r * s);
    let (tx, ty) = (-s, c); // tangent, clockwise
    v.push(pt(ex + c * 70.0, ey + s * 70.0));
    v.push(pt(ex + tx * 90.0, ey + ty * 90.0));
    v.push(pt(ex - c * 70.0, ey - s * 70.0));
    v.extend((0..=n).rev().map(|i| a0 + (a1 - a0) * f64::from(i) / f64::from(n)).map(|a| at(a, r - w / 2.0)));
    v
}

fn tick() -> Vec<(f64, f64)> {
    vec![(-95.0, 5.0), (-60.0, -30.0), (-25.0, 5.0), (65.0, -85.0), (100.0, -50.0), (-25.0, 75.0)]
}

fn ring() -> Pts {
    // an ellipse drawn not quite all the way round, slightly wobbly, so it looks drawn by hand
    let (n, w) = (120, 16.0);
    let (rx, ry) = (260.0, 150.0);
    let at = |a: f64, d: f64| {
        let k = 1.0 + 0.03 * (3.0 * a).sin();
        pt((rx * k + d) * a.cos(), (ry * k + d) * a.sin())
    };
    let angles: Vec<f64> = (0..=n).map(|i| -0.5 + TAU * 0.94 * f64::from(i) / f64::from(n)).collect();
    let mut v: Pts = angles.iter().map(|&a| at(a, w / 2.0)).collect();
    v.extend(angles.iter().rev().map(|&a| at(a, -w / 2.0)));
    v
}

fn stems() -> Vec<(f64, f64)> {
    // two stems rising from the right of each head, joined by a slanted beam
    vec![(-56.0, 110.0), (-56.0, -120.0), (162.0, -165.0), (162.0, 70.0), (138.0, 70.0), (138.0, -128.0), (-32.0, -93.0), (-32.0, 110.0)]
}

/// `p` turned by `degrees` about the origin, then moved to `at`.
fn rotated_at(p: &Pts, degrees: f64, at: (f64, f64)) -> Pts {
    rotated(p, degrees).into_iter().map(|q| pt(f64::from(q[0]) + at.0, f64::from(q[1]) + at.1)).collect()
}

fn bell() -> Pts {
    // a bell: a dome that flares out to a lip
    let mut v = Pts::new();
    let n = 24;
    // right side from the top down
    for i in 0..=n {
        let t = f64::from(i) / f64::from(n);
        let y = -150.0 + 260.0 * t;
        let x = 40.0 + 70.0 * (t * PI / 2.0).sin() + 30.0 * t.powi(3);
        v.push(pt(x, y));
    }
    v.push(pt(165.0, 120.0));
    v.push(pt(165.0, 140.0));
    v.push(pt(-165.0, 140.0));
    v.push(pt(-165.0, 120.0));
    for i in (0..=n).rev() {
        let t = f64::from(i) / f64::from(n);
        let y = -150.0 + 260.0 * t;
        let x = 40.0 + 70.0 * (t * PI / 2.0).sin() + 30.0 * t.powi(3);
        v.push(pt(-x, y));
    }
    // round top
    for i in 1..12 {
        let a = PI + PI * f64::from(i) / 12.0;
        v.push(pt(40.0 * a.cos(), -150.0 + 40.0 * a.sin()));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_layer_of_a_sticker_moves_together() {
        let all = templates();
        assert!(all.len() >= 20);
        for t in &all {
            assert_eq!(t.category, CATEGORY);
            t.validate().unwrap_or_else(|e| panic!("{}: {e}", t.name));
            let first = &t.layers[0];
            for l in &t.layers {
                // the same pivot: otherwise scaling and turning tear the drawing apart
                assert_eq!(l.params.get("position").map(|p| &p.value), first.params.get("position").map(|p| &p.value), "{}", t.name);
                for key in ["scale", "rotation", "position"] {
                    let keys = |e: &EffectInstance| e.params.get(key).map(|p| p.keyframes.clone()).unwrap_or_default();
                    assert_eq!(keys(l), keys(first), "{}: {key}", t.name);
                }
            }
            assert!(
                first.params.get("scale").is_some_and(|p| p.is_animated()) || first.params.get("position").is_some_and(|p| p.is_animated()),
                "{} does not move",
                t.name
            );
        }
    }
}
