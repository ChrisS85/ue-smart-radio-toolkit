// front.rs - the front of the radio: draws it with its screen, buttons, knobs and printed words, and turns mouse and keyboard into what the buttons and knobs do
use crate::radio::{Picture, HEIGHT, WIDTH};
use eframe::egui::{self, epaint, pos2, vec2, Align2, Color32, CornerRadius, FontId, Key, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The drawing is 560 x 690 points; every place below is in them.
pub const SIZE: Vec2 = vec2(560.0, 690.0);
const SCREEN: Rect = Rect { min: pos2(80.0, 46.0), max: pos2(480.0, 346.0) };

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sign {
    Digit(char),
    Home,
    Bell,
    Plus,
    Rew,
    Pause,
    Fwd,
    Back,
    Play,
    Power,
}

struct Button {
    /// The radio's name for the button.
    key: &'static str,
    at: Rect,
    sign: Sign,
    /// The printed word and the middle of its line.
    word: Option<(&'static str, Pos2)>,
}

const fn pill(key: &'static str, digit: char, x: f32, y: f32) -> Button {
    Button { key, at: Rect { min: pos2(x, y), max: pos2(x + 24.0, y + 52.0) }, sign: Sign::Digit(digit), word: None }
}

const fn round(key: &'static str, x: f32, y: f32, d: f32, sign: Sign, word: &'static str, wx: f32, wy: f32) -> Button {
    Button { key, at: Rect { min: pos2(x, y), max: pos2(x + d, y + d) }, sign, word: Some((word, pos2(wx, wy))) }
}

const BUTTONS: [Button; 15] = [
    pill("KEY_PRESET_1", '1', 31.0, 70.0),
    pill("KEY_PRESET_2", '2', 31.0, 170.0),
    pill("KEY_PRESET_3", '3', 31.0, 270.0),
    pill("KEY_PRESET_4", '4', 507.0, 70.0),
    pill("KEY_PRESET_5", '5', 507.0, 170.0),
    pill("KEY_PRESET_6", '6', 507.0, 270.0),
    round("KEY_HOME", 49.0, 383.0, 44.0, Sign::Home, "HOME", 71.0, 371.0),
    round("KEY_ALARM", 109.0, 383.0, 44.0, Sign::Bell, "ALARM", 131.0, 371.0),
    round("KEY_ADD", 169.0, 383.0, 44.0, Sign::Plus, "MORE", 191.0, 371.0),
    round("KEY_REW", 349.0, 383.0, 44.0, Sign::Rew, "REW", 371.0, 371.0),
    round("KEY_PAUSE", 409.0, 383.0, 44.0, Sign::Pause, "PAUSE", 431.0, 371.0),
    round("KEY_FWD", 469.0, 383.0, 44.0, Sign::Fwd, "FWD", 491.0, 371.0),
    round("KEY_BACK", 103.0, 449.0, 52.0, Sign::Back, "BACK", 129.0, 512.0),
    round("KEY_PLAY", 407.0, 449.0, 52.0, Sign::Play, "PLAY", 433.0, 512.0),
    round("KEY_POWER", 459.0, 605.0, 52.0, Sign::Power, "POWER", 485.0, 592.0),
];

struct Knob {
    middle: Pos2,
    radius: f32,
    /// Pressed: this button.
    key: &'static str,
    /// Turned one step to the left, to the right.
    left: &'static str,
    right: &'static str,
}

const DIAL: Knob = Knob { middle: pos2(281.0, 535.0), radius: 101.0, key: "KEY_GO", left: "scroll -1", right: "scroll 1" };
const VOLUME: Knob = Knob { middle: pos2(83.0, 631.0), radius: 38.0, key: "KEY_MUTE", left: "press KEY_VOLUME_DOWN", right: "press KEY_VOLUME_UP" };
const VOLUME_WORD: Pos2 = pos2(83.0, 580.0);

/// The keyboard: a key and the button it stands for.
const KEYS: [(Key, &str); 21] = [
    (Key::Enter, "KEY_GO"),
    (Key::ArrowRight, "KEY_GO"),
    (Key::ArrowLeft, "KEY_BACK"),
    (Key::Backspace, "KEY_BACK"),
    (Key::Escape, "KEY_BACK"),
    (Key::Home, "KEY_HOME"),
    (Key::H, "KEY_HOME"),
    (Key::A, "KEY_ALARM"),
    (Key::M, "KEY_ADD"),
    (Key::R, "KEY_REW"),
    (Key::Space, "KEY_PAUSE"),
    (Key::F, "KEY_FWD"),
    (Key::P, "KEY_PLAY"),
    (Key::O, "KEY_POWER"),
    (Key::Num1, "KEY_PRESET_1"),
    (Key::Num2, "KEY_PRESET_2"),
    (Key::Num3, "KEY_PRESET_3"),
    (Key::Num4, "KEY_PRESET_4"),
    (Key::Num5, "KEY_PRESET_5"),
    (Key::Num6, "KEY_PRESET_6"),
    (Key::Num0, "KEY_MUTE"),
];
/// Keys that turn a knob one step, again and again while they are held.
const TURNS: [(Key, &str); 7] = [
    (Key::ArrowUp, "scroll -1"),
    (Key::ArrowDown, "scroll 1"),
    (Key::PageUp, "press KEY_VOLUME_UP"),
    (Key::PageDown, "press KEY_VOLUME_DOWN"),
    (Key::Plus, "press KEY_VOLUME_UP"),
    (Key::Equals, "press KEY_VOLUME_UP"),
    (Key::Minus, "press KEY_VOLUME_DOWN"),
];

/// So long a button is held until the radio takes it as held; the radio's own time.
const HOLD: Duration = Duration::from_millis(1000);
/// A knob turned by the mouse gives one step for this angle.
const STEP: f32 = std::f32::consts::TAU / 24.0;

/// How long something is down: the time between the pictures of the window, each as at most a tenth of a second. So a
/// window that stands still for a moment does not make a short press a long one.
struct Clock {
    time: Duration,
    looked: Instant,
}

impl Clock {
    fn new() -> Clock {
        Clock { time: Duration::ZERO, looked: Instant::now() }
    }

    fn is_long(&mut self) -> bool {
        self.time += self.looked.elapsed().min(Duration::from_millis(100));
        self.looked = Instant::now();
        self.time >= HOLD
    }
}

/// A button that is down.
struct Down {
    since: Clock,
    held: bool,
}

/// The mouse on a knob.
struct Turn {
    /// Where it went down, and when.
    from: Pos2,
    since: Clock,
    /// It is turned, so its end is not a press.
    turned: bool,
    held: bool,
    angle: Option<f32>,
    rest: f32,
}

#[derive(Default)]
pub struct Front {
    down: HashMap<&'static str, Down>,
    turns: HashMap<&'static str, Turn>,
    wheel: HashMap<&'static str, f32>,
    /// The picture of the screen, drawn larger for sharp edges: its number of points for one, and which picture.
    texture: Option<(egui::TextureHandle, usize, Picture)>,
}

impl Front {
    /// Draws the radio into `area` and gives what was done with its buttons and knobs, for lua\viewer\link.lua.
    pub fn show(&mut self, ui: &mut egui::Ui, area: Rect, picture: Option<&Picture>) -> Vec<String> {
        let mut out = Vec::new();
        let scale = area.width() / SIZE.x;
        let place = |p: Pos2| area.min + p.to_vec2() * scale;
        let on = |r: Rect| Rect::from_min_max(place(r.min), place(r.max));
        let painter = ui.painter().clone();
        body(&painter, area, scale);
        self.screen(ui, on(SCREEN), picture);

        let mut pressed = Vec::new();
        for button in &BUTTONS {
            let at = on(button.at);
            let response = ui.interact(at, ui.scope_id().with(button.key), Sense::click_and_drag());
            named(&response, button.word.map_or(button.key.trim_start_matches("KEY_"), |w| w.0));
            let is_down = response.is_pointer_button_down_on();
            if is_down {
                pressed.push(button.key);
            }
            let looks_down = is_down || self.down.contains_key(button.key);
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            cap(&painter, at, at.width() / 2.0, looks_down, response.hovered());
            sign(&painter, at.center() + if looks_down { vec2(0.0, scale) } else { Vec2::ZERO }, scale, button.sign);
            if let Some((word, p)) = button.word {
                print(&painter, place(p), scale, word);
            }
        }
        for knob in [&DIAL, &VOLUME] {
            let (middle, radius) = (place(knob.middle), knob.radius * scale);
            let response = ui.interact(Rect::from_center_size(middle, Vec2::splat(radius * 2.0)), ui.scope_id().with(knob.key), Sense::click_and_drag());
            named(&response, if knob.key == DIAL.key { "KNOB" } else { "VOLUME" });
            self.knob(knob, &response, middle, radius, &mut out);
            let looks_down = self.down.contains_key(knob.key) || self.turns.get(knob.key).is_some_and(|t| !t.turned);
            cap(&painter, Rect::from_center_size(middle, Vec2::splat(radius * 2.0)), radius, looks_down && knob.key != DIAL.key, response.hovered());
            if knob.key == DIAL.key {
                let inner = 87.0 * scale;
                cap(&painter, Rect::from_center_size(middle, Vec2::splat(inner * 2.0)), inner, looks_down, response.hovered());
            }
        }
        print(&painter, place(VOLUME_WORD), scale, "VOLUME");

        self.wheel_over(ui, area, place(VOLUME.middle), VOLUME.radius * scale, &mut out);
        self.keyboard(ui.ctx(), &mut pressed, &mut out);
        self.buttons(&pressed, &mut out);
        if !self.down.is_empty() || !self.turns.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
        out
    }

    /// What is down now against what was: "down", after a second "hold", and at the end "press" (when not held) and "up".
    fn buttons(&mut self, pressed: &[&'static str], out: &mut Vec<String>) {
        for key in pressed {
            let down = self.down.entry(key).or_insert_with(|| {
                out.push(format!("down {key}"));
                Down { since: Clock::new(), held: false }
            });
            if down.since.is_long() && !down.held {
                down.held = true;
                out.push(format!("hold {key}"));
            }
        }
        self.down.retain(|key, down| {
            let stays = pressed.contains(key);
            if !stays {
                if !down.held {
                    out.push(format!("press {key}"));
                }
                out.push(format!("up {key}"));
            }
            stays
        });
    }

    /// The mouse on a knob: turned around its middle, or pressed and let go at one place.
    fn knob(&mut self, knob: &Knob, response: &egui::Response, middle: Pos2, radius: f32, out: &mut Vec<String>) {
        let is_down = response.is_pointer_button_down_on();
        let Some(at) = response.interact_pointer_pos().or_else(|| response.ctx.input(|i| i.pointer.interact_pos())) else { return };
        if is_down {
            let from = response.ctx.input(|i| i.pointer.press_origin()).unwrap_or(at);
            self.turns.entry(knob.key).or_insert_with(|| Turn { from, since: Clock::new(), turned: false, held: false, angle: None, rest: 0.0 });
        }
        let Some(turn) = self.turns.get_mut(knob.key) else { return };
        if !turn.turned && !turn.held {
            if turn.from.distance(at) > 5.0 {
                turn.turned = true;
                turn.angle = angle(turn.from, middle, radius);
            } else if is_down && turn.since.is_long() {
                turn.held = true;
                out.extend([format!("down {}", knob.key), format!("hold {}", knob.key)]);
            }
        }
        if turn.turned {
            let now = angle(at, middle, radius);
            if let (Some(now), Some(before)) = (now, turn.angle) {
                turn.rest += short_way(now - before);
                steps(&mut turn.rest, STEP, knob, out);
            }
            turn.angle = now.or(turn.angle);
        }
        if !is_down {
            if turn.held {
                out.push(format!("up {}", knob.key));
            } else if !turn.turned {
                out.extend(["down", "press", "up"].map(|w| format!("{w} {}", knob.key)));
            }
            self.turns.remove(knob.key);
        }
    }

    /// The mouse wheel turns the knob that the mouse is on; anywhere else on the radio it turns the large one.
    fn wheel_over(&mut self, ui: &egui::Ui, area: Rect, volume: Pos2, radius: f32, out: &mut Vec<String>) {
        let Some(at) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p)) else { return };
        let turned: f32 = ui.input(|i| {
            let of = |e: &egui::Event| match e {
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, .. } => -delta.y,
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Page, delta, .. } => -4.0 * delta.y,
                egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => -delta.y / 40.0,
                _ => 0.0,
            };
            i.events.iter().map(of).sum()
        });
        if turned != 0.0 {
            // up is louder on the volume knob, and up is the row above on the large one
            let (knob, turned) = if at.distance(volume) <= radius { (&VOLUME, -turned) } else { (&DIAL, turned) };
            let rest = self.wheel.entry(knob.key).or_default();
            *rest += turned;
            steps(rest, 1.0, knob, out);
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context, pressed: &mut Vec<&'static str>, out: &mut Vec<String>) {
        // a button of the window that has the keys, given by a program that reads the window aloud, keeps them
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        ctx.input(|i| {
            if i.modifiers.command || i.modifiers.alt || !i.focused {
                return;
            }
            pressed.extend(KEYS.iter().filter(|(key, _)| i.key_down(*key)).map(|(_, button)| *button));
            for event in &i.events {
                if let egui::Event::Key { key, pressed: true, .. } = event {
                    out.extend(TURNS.iter().filter(|(k, _)| k == key).map(|(_, turn)| turn.to_string()));
                }
            }
        });
    }

    fn screen(&mut self, ui: &egui::Ui, at: Rect, picture: Option<&Picture>) {
        let painter = ui.painter();
        painter.rect_filled(at, 0.0, Color32::BLACK);
        let Some(picture) = picture else { return };
        // The picture is made larger by a whole number first, every point as a square, and then brought to its size: the
        // edges stay sharp and all points come out alike, at any size of the window.
        let points = at.width() * ui.ctx().pixels_per_point();
        let times = ((points / WIDTH as f32).ceil() as usize).clamp(1, 8);
        if !self.texture.as_ref().is_some_and(|(_, t, p)| *t == times && std::sync::Arc::ptr_eq(p, picture)) {
            let image = larger(picture, times);
            match &mut self.texture {
                Some((texture, t, p)) => {
                    texture.set(image, egui::TextureOptions::LINEAR);
                    (*t, *p) = (times, picture.clone());
                }
                None => self.texture = Some((ui.ctx().load_texture("screen", image, egui::TextureOptions::LINEAR), times, picture.clone())),
            }
        }
        if let Some((texture, ..)) = &self.texture {
            painter.image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    }
}

/// A name for programs that read the window aloud or work it by names.
fn named(response: &egui::Response, name: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
}

/// The angle of the mouse around the middle of a knob; none near the middle, where a small move is a large angle.
fn angle(at: Pos2, middle: Pos2, radius: f32) -> Option<f32> {
    let v = at - middle;
    (v.length() > radius * 0.15).then(|| v.y.atan2(v.x))
}

/// An angle between half a turn to the left and half a turn to the right.
fn short_way(angle: f32) -> f32 {
    let half = std::f32::consts::PI;
    (angle + half).rem_euclid(2.0 * half) - half
}

/// Full steps out of what has been turned. A step comes at three quarters of its way, and the way back is as long, so a hand
/// that trembles does not turn the knob back and forth.
fn steps(rest: &mut f32, step: f32, knob: &Knob, out: &mut Vec<String>) {
    while rest.abs() >= step * 0.75 {
        out.push(if *rest > 0.0 { knob.right } else { knob.left }.to_string());
        *rest -= step * rest.signum();
    }
}

fn larger(picture: &[u8], times: usize) -> egui::ColorImage {
    let mut points = Vec::with_capacity(WIDTH * HEIGHT * times * times);
    for row in picture.chunks(WIDTH * 3) {
        let wide: Vec<Color32> = row.chunks(3).flat_map(|p| std::iter::repeat_n(Color32::from_rgb(p[0], p[1], p[2]), times)).collect();
        (0..times).for_each(|_| points.extend_from_slice(&wide));
    }
    egui::ColorImage::new([WIDTH * times, HEIGHT * times], points)
}

// ---- drawing -----------------------------------------------------------------------------------------------------------

const INK: Color32 = Color32::from_rgb(232, 232, 232);
const PRINT: Color32 = Color32::from_rgb(216, 216, 216);

fn mix(a: Color32, b: Color32, part: f32) -> Color32 {
    let one = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * part.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(one(a.r(), b.r()), one(a.g(), b.g()), one(a.b(), b.b()))
}

/// The case: rounded, lighter at the top.
fn body(painter: &Painter, area: Rect, scale: f32) {
    let radius = 34.0 * scale;
    let shadow = epaint::Shadow { offset: [0, (8.0 * scale) as i8], blur: (24.0 * scale) as u8, spread: 0, color: Color32::from_black_alpha(100) };
    painter.add(shadow.as_shape(area, CornerRadius::same(radius as u8)));
    let (top, upper, low) = (Color32::from_rgb(57, 64, 63), Color32::from_rgb(12, 15, 15), Color32::from_rgb(10, 12, 12));
    let color = |y: f32| {
        let part = (y - area.top()) / area.height();
        if part < 0.12 { mix(top, upper, part / 0.12) } else { mix(upper, low, (part - 0.12) / 0.88) }
    };
    // in stripes, close together where the corners and the light part are
    let mut mesh = Mesh::default();
    let mut heights: Vec<f32> = (0..=60).map(|i| radius * i as f32 / 60.0).flat_map(|d| [area.top() + d, area.bottom() - d]).collect();
    heights.extend((1..20).map(|i| area.top() + radius + (area.height() * 0.12 - radius).max(0.0) * i as f32 / 20.0));
    heights.push(area.top() + area.height() * 0.12);
    heights.sort_by(f32::total_cmp);
    for y in heights {
        let deep = (radius - (y - area.top()).min(area.bottom() - y)).max(0.0);
        let inset = radius - (radius * radius - deep * deep).max(0.0).sqrt();
        let n = mesh.vertices.len() as u32;
        mesh.colored_vertex(pos2(area.left() + inset, y), color(y));
        mesh.colored_vertex(pos2(area.right() - inset, y), color(y));
        if n > 0 {
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
    // a smooth edge over the stripes
    painter.rect_stroke(area, CornerRadius::same(radius as u8), Stroke::new(1.0, Color32::from_rgb(20, 24, 24)), StrokeKind::Middle);
}

/// A button or a knob: light from the upper left, a black edge.
fn cap(painter: &Painter, at: Rect, radius: f32, is_down: bool, hovered: bool) {
    let light = if is_down { 0.35 } else if hovered { -0.18 } else { 0.0 };
    let (bright, dark) = (Color32::from_rgb(76, 82, 84), Color32::from_rgb(29, 33, 34));
    let bright = if light < 0.0 { mix(bright, Color32::WHITE, 0.12) } else { mix(bright, dark, light) };
    let inner = at.shrink(0.5);
    let r = radius - 0.5;
    // the outline: two half circles, apart for a long button
    let half = (inner.height() / 2.0 - r).max(0.0);
    let n = 96;
    let edge: Vec<Pos2> = (0..n)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / n as f32;
            let side = if a.sin() >= 0.0 { half } else { -half };
            inner.center() + vec2(a.cos() * r, a.sin() * r + side)
        })
        .collect();
    let focus = inner.min + vec2(inner.width() * 0.4, inner.height() * 0.3);
    let far = inner.max - focus;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(focus, bright);
    for p in &edge {
        mesh.colored_vertex(*p, mix(bright, dark, (*p - focus).length() / far.length()));
    }
    for i in 0..n as u32 {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n as u32);
    }
    painter.add(Shape::mesh(mesh));
    painter.add(Shape::closed_line(edge, Stroke::new(1.2, Color32::BLACK)));
}

fn print(painter: &Painter, at: Pos2, scale: f32, word: &str) {
    painter.text(at, Align2::CENTER_CENTER, word, FontId::proportional(11.5 * scale), PRINT);
}

/// The sign on a button, 14 points large.
fn sign(painter: &Painter, at: Pos2, scale: f32, sign: Sign) {
    let p = |x: f32, y: f32| at + vec2(x, y) * scale;
    let line = Stroke::new(1.6 * scale, INK);
    let fill = |points: Vec<Pos2>| Shape::convex_polygon(points, INK, Stroke::NONE);
    let right = |x: f32| fill(vec![p(x, -5.0), p(x + 6.0, 0.0), p(x, 5.0)]);
    let left = |x: f32| fill(vec![p(x, -5.0), p(x, 5.0), p(x - 6.0, 0.0)]);
    let bar = |x: f32| fill(vec![p(x, -5.5), p(x + 3.6, -5.5), p(x + 3.6, 5.5), p(x, 5.5)]);
    match sign {
        Sign::Digit(c) => {
            painter.text(at, Align2::CENTER_CENTER, c, FontId::new(13.0 * scale, bold(painter.ctx())), INK);
        }
        Sign::Home => {
            painter.add(Shape::closed_line(vec![p(0.0, -5.5), p(5.0, -0.8), p(5.0, 5.0), p(-5.0, 5.0), p(-5.0, -0.8)], line));
        }
        Sign::Bell => {
            // the dome in stripes, because its outline is not convex
            let mut mesh = Mesh::default();
            for i in 0..=20u32 {
                let y = -7.5 + 11.5 * i as f32 / 20.0;
                let half = if y < -4.5 { 1.3 + (y + 7.5) * 0.9 } else if y < 1.5 { 4.0 + (1.0 - ((1.5 - y) / 6.0).powi(2)) } else { 5.0 + (y - 1.5) * 0.65 };
                mesh.colored_vertex(p(-half, y), INK);
                mesh.colored_vertex(p(half, y), INK);
                if i > 0 {
                    mesh.add_triangle(2 * i - 2, 2 * i - 1, 2 * i);
                    mesh.add_triangle(2 * i - 1, 2 * i, 2 * i + 1);
                }
            }
            painter.add(Shape::mesh(mesh));
            painter.add(fill((0..=12).map(|i| std::f32::consts::PI * i as f32 / 12.0).map(|a| p(1.9 * a.cos(), 5.2 + 1.9 * a.sin())).collect()));
        }
        Sign::Plus => {
            painter.line_segment([p(-4.0, 0.0), p(4.0, 0.0)], line);
            painter.line_segment([p(0.0, -4.0), p(0.0, 4.0)], line);
        }
        Sign::Rew => {
            painter.extend([left(0.0), left(6.0)]);
        }
        Sign::Fwd => {
            painter.extend([right(-6.0), right(0.0)]);
        }
        Sign::Pause => {
            painter.extend([bar(-5.2), bar(1.6)]);
        }
        Sign::Play => {
            painter.add(fill(vec![p(-4.0, -6.0), p(6.0, 0.0), p(-4.0, 6.0)]));
        }
        Sign::Back => {
            painter.line_segment([p(-5.5, 0.0), p(5.5, 0.0)], line);
            painter.add(fill(vec![p(-6.5, 0.0), p(-2.0, -3.6), p(-2.0, 3.6)]));
        }
        Sign::Power => {
            let arc = (0..=24).map(|i| (-50.0 + 280.0 * i as f32 / 24.0).to_radians()).map(|a| p(5.0 * a.cos(), 5.0 * a.sin() + 0.5)).collect();
            painter.add(Shape::line(arc, line));
            painter.line_segment([p(0.0, -6.5), p(0.0, 0.0)], line);
        }
    }
}

/// The bold letters when Windows' own are there (main.rs), otherwise the ordinary ones.
fn bold(ctx: &egui::Context) -> egui::FontFamily {
    let family = egui::FontFamily::Name("bold".into());
    if ctx.fonts(|f| f.definitions().families.contains_key(&family)) {
        family
    } else {
        egui::FontFamily::Proportional
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_press_and_a_long_one() {
        let mut front = Front::default();
        let mut out = Vec::new();
        front.buttons(&["KEY_HOME"], &mut out);
        front.buttons(&["KEY_HOME"], &mut out);
        front.buttons(&[], &mut out);
        assert_eq!(out, ["down KEY_HOME", "press KEY_HOME", "up KEY_HOME"]);
        out.clear();
        front.buttons(&["KEY_HOME"], &mut out);
        front.down.get_mut("KEY_HOME").unwrap().since.time = HOLD;
        front.buttons(&["KEY_HOME"], &mut out);
        front.buttons(&["KEY_HOME"], &mut out);
        front.buttons(&[], &mut out);
        assert_eq!(out, ["down KEY_HOME", "hold KEY_HOME", "up KEY_HOME"]);
    }

    #[test]
    fn a_knob_steps_with_its_angle_in_both_directions() {
        let mut out = Vec::new();
        let mut rest = STEP * 2.5;
        steps(&mut rest, STEP, &DIAL, &mut out);
        assert_eq!(out, ["scroll 1", "scroll 1"]);
        rest -= STEP * 1.4;
        steps(&mut rest, STEP, &DIAL, &mut out);
        assert_eq!(out.last().unwrap(), "scroll -1");
        assert_eq!(out.len(), 3);
        // over the place where the angle begins again
        let (a, b) = (3.1f32, -3.1f32);
        assert!((short_way(b - a) - 0.0832).abs() < 0.001 && (short_way(a - b) + 0.0832).abs() < 0.001);
        assert_eq!(angle(pos2(10.0, 10.0), pos2(10.0, 10.0), 100.0), None);
    }

    #[test]
    fn every_button_of_the_radio_is_there_once_and_has_a_key() {
        let mut names: Vec<&str> = BUTTONS.iter().map(|b| b.key).chain([DIAL.key, VOLUME.key]).collect();
        for name in &names {
            assert!(KEYS.iter().any(|(_, k)| k == name), "{name} has no key");
        }
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 17);
        let whole = Rect::from_min_size(Pos2::ZERO, SIZE);
        for (i, b) in BUTTONS.iter().enumerate() {
            assert!(whole.contains_rect(b.at) && !b.at.intersects(SCREEN), "{}", b.key);
            assert!(BUTTONS[i + 1..].iter().all(|o| !o.at.intersects(b.at)), "{}", b.key);
            assert!(b.at.center().distance(DIAL.middle) > DIAL.radius + b.at.width() / 2.0, "{}", b.key);
        }
    }

    #[test]
    fn a_picture_is_made_larger_point_by_point() {
        let mut picture = vec![0u8; WIDTH * HEIGHT * 3];
        picture[..3].copy_from_slice(&[9, 8, 7]);
        let image = larger(&picture, 2);
        let c = Color32::from_rgb(9, 8, 7);
        assert_eq!(image.resolution(), [WIDTH * 2, HEIGHT * 2]);
        assert_eq!([image[(0, 0)], image[(1, 1)], image[(2, 0)]], [c, c, Color32::BLACK]);
    }
}
