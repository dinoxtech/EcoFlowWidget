//! Tray icons drawn at the exact small-icon size. All styles from the design proposals.
use crate::model::Source;
use ab_glyph::{Font, FontVec, PxScale, ScaleFont};

pub fn size() -> u32 { crate::platform::tray_size() }

/// (code, label shown in settings)
pub fn styles() -> [(&'static str, &'static str); 7] { [
    ("", crate::t!("Число + ⚡ / ☀ / перекреслена ⚡", "Number + ⚡ / ☀ / crossed-out ⚡")),
    ("A", crate::t!("A · плитка з числом + кружок джерела в куті", "A · tile with number + source badge in the corner")),
    ("B", crate::t!("B · батарейка з числом + кружок джерела", "B · battery with number + source badge")),
    ("C", crate::t!("C · кільце заряду + символ джерела", "C · charge ring + source symbol")),
    ("D", crate::t!("D · колір плитки = джерело, число = заряд", "D · tile colour = source, number = charge")),
    ("E", crate::t!("E · колір плитки = заряд, смужка внизу = джерело", "E · tile colour = charge, bottom stripe = source")),
    ("F", crate::t!("F · два значки: заряд і джерело окремо", "F · two icons: charge and source separately")),
] }

type Rgba = [u8; 4];
const GREEN: Rgba = [34, 150, 80, 255];
const YEL: Rgba = [205, 140, 0, 255];
const RED: Rgba = [210, 45, 50, 255];
const GREY: Rgba = [100, 103, 110, 255];
const BLUE: Rgba = [30, 120, 230, 255];
const SUN: Rgba = [240, 150, 0, 255];
const WHITE: Rgba = [255, 255, 255, 255];
const DARK: Rgba = [20, 20, 24, 255];
const TRACK: Rgba = [60, 62, 68, 255];

fn level(p: f64) -> Rgba { if p >= 50.0 { GREEN } else if p >= 20.0 { YEL } else { RED } }
fn src_col(s: Source) -> Rgba { match s { Source::Grid | Source::Both => BLUE, Source::Sun => SUN, Source::None => RED, Source::Unknown => GREY } }

struct Canvas { s: u32, px: Vec<u8> }
impl Canvas {
    fn new(s: u32) -> Self { Canvas { s, px: vec![0; (s * s * 4) as usize] } }
    fn blend(&mut self, x: i32, y: i32, c: Rgba, a: f32) {
        if x < 0 || y < 0 || x >= self.s as i32 || y >= self.s as i32 || a <= 0.0 { return; }
        let i = ((y as u32 * self.s + x as u32) * 4) as usize;
        let a = a.min(1.0) * c[3] as f32 / 255.0;
        let da = self.px[i + 3] as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        if oa <= 0.0 { return; }
        for k in 0..3 {
            self.px[i + k] = ((c[k] as f32 * a + self.px[i + k] as f32 * da * (1.0 - a)) / oa) as u8;
        }
        self.px[i + 3] = (oa * 255.0) as u8;
    }
    fn fill(&mut self, c: Rgba, inside: impl Fn(f32, f32) -> bool) {
        let s = self.s as f32;
        for y in 0..self.s as i32 {
            for x in 0..self.s as i32 {
                let mut n = 0;
                for sy in 0..4 { for sx in 0..4 {
                    if inside((x as f32 + (sx as f32 + 0.5) / 4.0) / s, (y as f32 + (sy as f32 + 0.5) / 4.0) / s) { n += 1 }
                } }
                self.blend(x, y, c, n as f32 / 16.0);
            }
        }
    }
    fn rect(&mut self, c: Rgba, x0: f32, y0: f32, x1: f32, y1: f32) { self.fill(c, |x, y| x >= x0 && x <= x1 && y >= y0 && y <= y1) }
    fn circle(&mut self, c: Rgba, cx: f32, cy: f32, r: f32) { self.fill(c, |x, y| (x - cx).powi(2) + (y - cy).powi(2) <= r * r) }
    fn rrect_in(&mut self, c: Rgba, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
        self.fill(c, |x, y| {
            if x < x0 || x > x1 || y < y0 || y > y1 { return false; }
            let dx = (x0 + r - x).max(x - (x1 - r)).max(0.0);
            let dy = (y0 + r - y).max(y - (y1 - r)).max(0.0);
            dx * dx + dy * dy <= r * r
        });
    }
    fn tile(&mut self, c: Rgba) { self.rrect_in(c, 0.0, 0.0, 1.0, 1.0, 0.2) }
    fn line(&mut self, c: Rgba, x0: f32, y0: f32, x1: f32, y1: f32, w: f32) {
        self.fill(c, |x, y| {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let t = (((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            ((x - x0 - t * dx).powi(2) + (y - y0 - t * dy).powi(2)).sqrt() <= w / 2.0
        })
    }
    fn arc(&mut self, c: Rgba, cx: f32, cy: f32, r: f32, w: f32, frac: f32) {
        let tau = std::f32::consts::TAU;
        self.fill(c, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            if (d - r).abs() > w / 2.0 { return false; }
            let mut a = (y - cy).atan2(x - cx) + std::f32::consts::FRAC_PI_2;
            if a < 0.0 { a += tau }
            a <= frac * tau
        })
    }
    fn poly(&mut self, c: Rgba, pts: &[(f32, f32)]) {
        self.fill(c, |x, y| {
            let mut inside = false;
            let n = pts.len();
            for i in 0..n {
                let (xi, yi) = pts[i];
                let (xj, yj) = pts[(i + n - 1) % n];
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi { inside = !inside }
            }
            inside
        });
    }
    fn text_in(&mut self, font: &FontVec, t: &str, c: Rgba, b: (f32, f32, f32, f32), outline: bool) {
        let s = self.s as f32;
        let (bx0, by0, bx1, by1) = (b.0 * s, b.1 * s, b.2 * s, b.3 * s);
        let mut px = s * 1.3;
        loop {
            let sf = font.as_scaled(PxScale::from(px));
            let w: f32 = t.chars().map(|ch| sf.h_advance(font.glyph_id(ch))).sum();
            let h = sf.ascent() * 0.72;
            if (w <= bx1 - bx0 && h <= by1 - by0) || px < 6.0 {
                let base = (by0 + by1 + h) / 2.0;
                let x0 = (bx0 + bx1 - w) / 2.0;
                let passes: Vec<(f32, f32, Rgba)> = if outline {
                    vec![(-1.0, 0.0, DARK), (1.0, 0.0, DARK), (0.0, -1.0, DARK), (0.0, 1.0, DARK), (0.0, 0.0, c)]
                } else { vec![(0.0, 0.0, c)] };
                for (ox, oy, col) in passes {
                    let mut x = x0;
                    for ch in t.chars() {
                        let g = font.glyph_id(ch).with_scale_and_position(PxScale::from(px), ab_glyph::point(x + ox, base + oy));
                        x += sf.h_advance(font.glyph_id(ch));
                        if let Some(o) = font.outline_glyph(g) {
                            let bb = o.px_bounds();
                            o.draw(|gx, gy, cov| self.blend(bb.min.x as i32 + gx as i32, bb.min.y as i32 + gy as i32, col, cov));
                        }
                    }
                }
                return;
            }
            px -= 0.5;
        }
    }
    fn plug(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.rrect_in(c, cx - r * 0.6, cy - r * 0.15, cx + r * 0.6, cy + r * 0.5, r * 0.15);
        self.rect(c, cx - r * 0.38, cy - r * 0.7, cx - r * 0.18, cy - r * 0.15);
        self.rect(c, cx + r * 0.18, cy - r * 0.7, cx + r * 0.38, cy - r * 0.15);
        self.rect(c, cx - r * 0.1, cy + r * 0.5, cx + r * 0.1, cy + r * 0.85);
    }
    fn sun(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.circle(c, cx, cy, r * 0.42);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::PI / 4.0;
            self.line(c, cx + a.cos() * r * 0.62, cy + a.sin() * r * 0.62, cx + a.cos() * r * 0.95, cy + a.sin() * r * 0.95, r * 0.2);
        }
    }
    fn cross(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        self.line(c, cx - r * 0.6, cy - r * 0.6, cx + r * 0.6, cy + r * 0.6, r * 0.32);
        self.line(c, cx - r * 0.6, cy + r * 0.6, cx + r * 0.6, cy - r * 0.6, r * 0.32);
    }
    fn bolt(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        let p = [(0.62, 0.04), (0.22, 0.56), (0.48, 0.56), (0.38, 0.96), (0.80, 0.42), (0.54, 0.42)];
        let pts: Vec<(f32, f32)> = p.iter().map(|(x, y)| (cx + (x - 0.5) * 2.0 * r, cy + (y - 0.5) * 2.0 * r)).collect();
        self.poly(c, &pts);
    }
    fn badge(&mut self, src: Source, cx: f32, cy: f32, r: f32) {
        self.circle(DARK, cx, cy, r + 0.05);
        self.circle(src_col(src), cx, cy, r);
        match src {
            Source::Grid => self.plug(cx, cy, r * 0.8, WHITE),
            Source::Sun => self.sun(cx, cy, r * 0.85, DARK),
            Source::None => self.cross(cx, cy, r * 0.75, WHITE),
            Source::Both => { self.fill(SUN, |x, y| x < cx && (x - cx).powi(2) + (y - cy).powi(2) <= r * r); self.plug(cx + r * 0.4, cy, r * 0.5, WHITE); }
            Source::Unknown => {}
        }
    }
    fn icon(self) -> Vec<u8> { self.px }
}

pub fn light_taskbar() -> bool { crate::platform::light_bar() }

pub struct Painter { font: FontVec }
impl Painter {
    pub fn new() -> Option<Painter> {
        let d = std::fs::read(crate::platform::fonts()[1].clone()?).ok()?;
        Some(Painter { font: FontVec::try_from_vec(d).ok()? })
    }

    /// Main icon and, for two-icon styles, the second one.
    pub fn render(&self, style: &str, pct: Option<f64>, src: Source, online: bool) -> (tray_icon::Icon, Option<tray_icon::Icon>) {
        let s = size();
        let (a, b) = self.render_px(style, pct, src, online, s);
        (tray_icon::Icon::from_rgba(a, s, s).unwrap(), b.map(|b| tray_icon::Icon::from_rgba(b, s, s).unwrap()))
    }
    /// raw RGBA at any size (used for previews in settings)
    pub fn render_px(&self, style: &str, pct: Option<f64>, src: Source, online: bool, s: u32) -> (Vec<u8>, Option<Vec<u8>>) {
        let off = !online || pct.is_none();
        let p = pct.unwrap_or(0.0);
        let t = pct.map(|p| (p.round() as i64).clamp(0, 100).to_string()).unwrap_or("—".into());
        let src = if off { Source::Unknown } else { src };
        let col = if off { GREY } else { level(p) };
        let f = &self.font;
        let mut c = Canvas::new(s);
        match style {
            "A" => {
                c.tile(col);
                if off { c.text_in(f, &t, WHITE, (0.05, 0.05, 0.95, 0.95), false) } else {
                    c.text_in(f, &t, WHITE, (0.02, 0.02, 0.72, 0.62), false);
                    c.badge(src, 0.76, 0.76, 0.21);
                }
                (c.icon(), None)
            }
            "B" => {
                c.rrect_in(WHITE, 0.02, 0.18, 0.86, 0.78, 0.12);
                c.rrect_in(DARK, 0.09, 0.25, 0.79, 0.71, 0.07);
                c.rect(WHITE, 0.88, 0.36, 0.97, 0.60);
                c.rrect_in(col, 0.12, 0.28, 0.12 + 0.64 * (p as f32 / 100.0).clamp(0.05, 1.0), 0.68, 0.05);
                c.text_in(f, &t, WHITE, (0.08, 0.24, 0.80, 0.72), true);
                if !off { c.badge(src, 0.79, 0.79, 0.19); }
                (c.icon(), None)
            }
            "C" => {
                c.arc(TRACK, 0.5, 0.5, 0.42, 0.14, 1.0);
                c.arc(col, 0.5, 0.5, 0.42, 0.14, (p as f32 / 100.0).clamp(0.0, 1.0));
                c.text_in(f, &t, if light_taskbar() { DARK } else { WHITE }, (0.2, 0.18, 0.8, 0.56), false);
                match src {
                    Source::Grid => c.plug(0.5, 0.72, 0.17, BLUE),
                    Source::Sun => c.sun(0.5, 0.72, 0.17, SUN),
                    Source::Both => { c.plug(0.4, 0.72, 0.13, BLUE); c.sun(0.62, 0.72, 0.13, SUN); }
                    Source::None => c.cross(0.5, 0.72, 0.15, RED),
                    Source::Unknown => {}
                }
                (c.icon(), None)
            }
            "D" => {
                c.tile(src_col(src));
                if src == Source::Both { c.poly(SUN, &[(0.1, 1.0), (1.0, 1.0), (1.0, 0.1)]); }
                c.text_in(f, &t, WHITE, (0.05, 0.05, 0.95, 0.95), false);
                (c.icon(), None)
            }
            "E" => {
                c.tile(col);
                c.text_in(f, &t, WHITE, (0.05, 0.0, 0.95, 0.76), false);
                match src {
                    Source::Both => { c.rect(BLUE, 0.0, 0.8, 0.5, 1.0); c.rect(SUN, 0.5, 0.8, 1.0, 1.0); }
                    Source::None => { for i in 0..5 { let x = i as f32 * 0.2; c.rect(WHITE, x, 0.8, x + 0.1, 1.0); } }
                    Source::Unknown => {}
                    other => c.rect(src_col(other), 0.0, 0.8, 1.0, 1.0),
                }
                (c.icon(), None)
            }
            "F" => {
                c.tile(col);
                c.text_in(f, &t, WHITE, (0.05, 0.05, 0.95, 0.95), false);
                let mut d = Canvas::new(s);
                d.circle(src_col(src), 0.5, 0.5, 0.5);
                match src {
                    Source::Grid | Source::Both => {
                        d.plug(0.5, 0.5, 0.42, WHITE);
                        if src == Source::Both { d.circle(DARK, 0.79, 0.79, 0.21); d.circle(SUN, 0.79, 0.79, 0.17); }
                    }
                    Source::Sun => d.sun(0.5, 0.5, 0.42, WHITE),
                    Source::None => d.cross(0.5, 0.5, 0.36, WHITE),
                    Source::Unknown => d.text_in(f, "?", WHITE, (0.2, 0.2, 0.8, 0.8), false),
                }
                (c.icon(), Some(d.icon()))
            }
            _ => {
                let light = light_taskbar();
                let ncol: Rgba = if off { if light { [110, 110, 115, 255] } else { [160, 162, 168, 255] } }
                    else if p >= 50.0 { if light { [22, 130, 64, 255] } else { [70, 210, 120, 255] } }
                    else if p >= 20.0 { if light { [176, 112, 0, 255] } else { [240, 185, 50, 255] } }
                    else if light { [200, 30, 40, 255] } else { [255, 100, 100, 255] };
                c.text_in(f, &t, ncol, (0.0, 0.05, 1.0, 0.95), false);
                let grey: Rgba = if light { [120, 120, 126, 255] } else { [150, 152, 158, 255] };
                let mut d = Canvas::new(s);
                match src {
                    Source::Grid => d.bolt(0.5, 0.5, 0.48, [245, 130, 20, 255]),
                    Source::Sun => d.sun(0.5, 0.5, 0.48, [245, 180, 0, 255]),
                    Source::Both => { d.sun(0.38, 0.4, 0.36, [245, 180, 0, 255]); d.bolt(0.7, 0.66, 0.32, [245, 130, 20, 255]); }
                    Source::None => {
                        d.bolt(0.5, 0.5, 0.48, grey);
                        let bg: Rgba = if light { [235, 238, 242, 255] } else { [32, 32, 32, 255] };
                        d.line(bg, 0.12, 0.12, 0.88, 0.88, 0.2);
                        d.line(grey, 0.12, 0.12, 0.88, 0.88, 0.1);
                    }
                    Source::Unknown => d.text_in(f, "?", grey, (0.2, 0.1, 0.8, 0.9), false),
                }
                (c.icon(), Some(d.icon()))
            }
        }
    }
}
