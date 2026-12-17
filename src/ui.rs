use crate::config::{autostart, dpapi, Config, Device};
use crate::history;
use crate::model::{self, fmt_min, Source, View};
use crate::store::{self, Shared, Station};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, ViewportCommand};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;
use tray_icon::{menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem}, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const BG: Color32 = Color32::from_rgb(22, 23, 27);
const CARD: Color32 = Color32::from_rgb(32, 34, 40);
const FG: Color32 = Color32::from_rgb(242, 243, 245);
const DIM: Color32 = Color32::from_rgb(160, 163, 172);
const LINE: Color32 = Color32::from_rgb(51, 54, 61);
const GREEN: Color32 = Color32::from_rgb(62, 207, 110);
const YEL: Color32 = Color32::from_rgb(232, 184, 58);
const RED: Color32 = Color32::from_rgb(255, 120, 122);
const BLUE: Color32 = Color32::from_rgb(74, 163, 255);
const ORANGE: Color32 = Color32::from_rgb(255, 140, 60);
const ERRBG: Color32 = Color32::from_rgb(42, 29, 31);

fn level(p: f64) -> Color32 { if p >= 50.0 { GREEN } else if p >= 20.0 { YEL } else { RED } }
fn font(sz: f32) -> FontId { FontId::new(sz, FontFamily::Proportional) }
fn bold(sz: f32) -> FontId { FontId::new(sz, FontFamily::Name("bold".into())) }
fn mono(sz: f32) -> FontId { FontId::new(sz, FontFamily::Monospace) }
fn icon(sz: f32) -> FontId { FontId::new(sz, FontFamily::Name("icons".into())) }

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode { Hidden, Compact, Overview, Details(usize), Strip, Outage, Settings, Menu }

enum Ev { Tray(TrayIconEvent), Menu(MenuEvent) }

struct SettingsForm {
    lang: String,
    upd_rx: Option<Receiver<Result<Option<(String, String, Vec<String>)>, String>>>, upd: String, upd_link: Option<String>,
    tab: u8, strip: bool, style: String, ak: String, sk: String, email: String, pw: String, auto: bool, host: Option<String>,
    found: Vec<(String, String, bool, bool)>, status: String, app_status: String,
    rx: Option<Receiver<Result<(String, Vec<serde_json::Value>), String>>>,
    app_rx: Option<Receiver<Result<Vec<serde_json::Value>, String>>>,
}

pub struct App {
    cfg: Config, st: Shared, mode: Mode, base: Mode, rx: Receiver<Ev>,
    tray_chg: Option<TrayIcon>, tray_src: Option<TrayIcon>, painter: Option<crate::icons::Painter>,
    last_tray: String, ids: [tray_icon::menu::MenuId; 5], applied: Option<(Mode, [i32; 4])>,
    was_focused: bool, outage_on: bool, outage_since: Option<u64>, outage_dismissed: bool,
    form: Option<SettingsForm>, open_err: Option<(usize, usize)>, rounded: bool, placed: Option<(Mode, Pos2, Instant)>, details_h: f32, menu_at: Pos2,
    preview_cache: Vec<Vec<(egui::TextureHandle, Option<egui::TextureHandle>)>>,
    ctl_rx: Option<Receiver<Result<String, String>>>, ctl_msg: (String, bool, Option<Instant>),
    sliders: std::collections::HashMap<String, f32>, confirm_off: Option<(String, Instant)>,
}

fn load_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    let paths = crate::platform::fonts();
    for (name, path) in ["segoe", "segoeb", "sym", "cons", "icons"].iter().zip(paths.iter()) {
        if let Some(d) = path.as_ref().and_then(|p| std::fs::read(p).ok()) {
            f.font_data.insert(name.to_string(), std::sync::Arc::new(egui::FontData::from_owned(d)));
        }
    }
    let has = |f: &egui::FontDefinitions, n: &str| f.font_data.contains_key(n);
    let mut prop = vec![];
    if has(&f, "segoe") { prop.push("segoe".to_string()) }
    if has(&f, "sym") { prop.push("sym".to_string()) }
    let mut mo = vec![];
    if has(&f, "cons") { mo.push("cons".to_string()) }
    if has(&f, "sym") { mo.push("sym".to_string()) }
    let mut bo = vec![];
    if has(&f, "segoeb") { bo.push("segoeb".to_string()) } else { bo.extend(prop.clone()) }
    if has(&f, "sym") { bo.push("sym".to_string()) }
    for (fam, list) in [(FontFamily::Proportional, prop), (FontFamily::Monospace, mo)] {
        let e = f.families.entry(fam).or_default();
        for (i, n) in list.into_iter().enumerate() { e.insert(i, n) }
    }
    let defaults = f.families[&FontFamily::Proportional].clone();
    let mut ic = if has(&f, "icons") { vec!["icons".to_string()] } else { vec![] };
    ic.extend(defaults.clone());
    f.families.insert(FontFamily::Name("icons".into()), ic);
    bo.extend(defaults);
    f.families.insert(FontFamily::Name("bold".into()), bo);
    ctx.set_fonts(f);
}

fn round_corners() -> bool { crate::platform::round_corners("EcoFlow") }

fn work_area(ctx: &egui::Context) -> Rect {
    if let Some([l, t, r, b]) = crate::platform::work_area() { return Rect::from_min_max(pos2(l, t), pos2(r, b)); }
    // macOS: whole monitor minus the menu bar, in physical px
    let ppp = ctx.pixels_per_point();
    let m = ctx.input(|i| i.viewport().monitor_size).unwrap_or(vec2(1440.0, 900.0));
    Rect::from_min_max(pos2(0.0, 28.0 * ppp), pos2(m.x * ppp, m.y * ppp))
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> App {
        load_fonts(&cc.egui_ctx);
        let cfg = Config::load();
        let ctx = cc.egui_ctx.clone();
        let st = if cfg.configured() { let mut vis = cfg.clone(); vis.devices.retain(|d| !d.hidden); store::start(&vis, std::sync::Arc::new(move || ctx.request_repaint())) } else { Default::default() };
        let (tx, rx): (Sender<Ev>, Receiver<Ev>) = channel();
        {
            let (tx, ctx) = (tx.clone(), cc.egui_ctx.clone());
            TrayIconEvent::set_event_handler(Some(move |e| { let _ = tx.send(Ev::Tray(e)); ctx.request_repaint(); }));
        }
        {
            let (tx, ctx) = (tx.clone(), cc.egui_ctx.clone());
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| { let _ = tx.send(Ev::Menu(e)); ctx.request_repaint(); })));
        }
        let items = [
            MenuItem::new(crate::t!("Віджет", "Widget"), true, None), MenuItem::new(crate::t!("Смужка над панеллю задач", "Strip above the taskbar"), true, None),
            MenuItem::new(crate::t!("Історія", "History"), true, None), MenuItem::new(crate::t!("Налаштування", "Settings"), true, None), MenuItem::new(crate::t!("Закрити", "Close"), true, None),
        ];
        let ids = [items[0].id().clone(), items[1].id().clone(), items[2].id().clone(), items[3].id().clone(), items[4].id().clone()];
        let painter = crate::icons::Painter::new();
        let mk = |icon: Option<tray_icon::Icon>, tip: &str| {
            let mut b = TrayIconBuilder::new().with_tooltip(tip).with_menu_on_left_click(false);
            if let Some(i) = icon { b = b.with_icon(i); }
            b.build().ok()
        };
        let first = painter.as_ref().map(|p| p.render(&cfg.tray_style, None, Source::Unknown, false));
        // second icon first so the charge icon ends up to the left of it
        let tray_chg = first.as_ref().and_then(|f| mk(Some(f.0.clone()), "EcoFlow"));
        let tray_src = first.and_then(|f| f.1).and_then(|i| mk(Some(i), crate::t!("EcoFlow: джерело", "EcoFlow: source")));
        crate::log(&format!("start: tray icons chg={} src={} size={}", tray_chg.is_some(), tray_src.is_some(), crate::icons::size()));
        let base = if cfg.strip { Mode::Strip } else { Mode::Hidden };
        let mut app = App {
            cfg, st, mode: base, base, rx, tray_chg, tray_src, painter, last_tray: String::new(), ids, applied: None,
            was_focused: false, outage_on: false, outage_since: None, outage_dismissed: false, form: None, open_err: None, rounded: false, placed: None, details_h: 620.0, menu_at: Pos2::ZERO, preview_cache: vec![],
            ctl_rx: None, ctl_msg: (String::new(), true, None), sliders: Default::default(), confirm_off: None,
        };
        if !app.cfg.configured() { app.open_settings(); }
        // restarted after "Save": reopen settings on the same tab
        else if let Some(t) = std::env::args().skip_while(|a| a != "--settings").nth(1).and_then(|t| t.parse::<u8>().ok()) {
            app.open_settings();
            if let Some(f) = app.form.as_mut() { f.tab = t; }
        }
        app
    }

    fn open_settings(&mut self) {
        let c = &self.cfg;
        let live = self.stations();
        let found = c.devices.iter().map(|d| {
            let on = live.iter().find(|s| s.sn == d.sn).map(|s| s.online && !s.q.is_empty()).unwrap_or(false);
            (d.sn.clone(), d.name.clone(), !d.hidden, on)
        }).collect();
        self.form = Some(SettingsForm {
            lang: crate::i18n::resolve(&c.lang).to_string(),
            upd_rx: None, upd: String::new(), upd_link: None,
            tab: if c.configured() { 0 } else { 1 }, strip: c.strip, style: c.tray_style.clone(), ak: c.access_key.clone(), sk: c.secret_key.clone(), email: c.app_email.clone(), pw: String::new(),
            auto: autostart::enabled(), host: c.host.clone(), found, status: String::new(), app_status: String::new(),
            rx: None, app_rx: None,
        });
        self.mode = Mode::Settings;
    }

    fn stations(&self) -> Vec<Station> { self.st.lock().unwrap().stations.clone() }
    fn main_idx(_st: &[Station]) -> usize { 0 }

    fn size(&self, n: usize) -> egui::Vec2 {
        match self.mode {
            Mode::Compact => vec2(330.0, 240.0),
            Mode::Menu => vec2(290.0, 246.0),
            Mode::Overview => vec2(420.0, 54.0 + 156.0 * ((n.max(1) + 2) / 3) as f32 + 160.0),
            Mode::Details(_) => vec2(560.0, self.details_h),
            Mode::Strip => vec2(175.0 * n as f32 + 200.0, 44.0),
            Mode::Outage => vec2(440.0, 330.0),
            Mode::Settings => vec2(820.0, 640.0),
            Mode::Hidden => vec2(10.0, 10.0),
        }
    }

    fn apply_window(&mut self, ctx: &egui::Context, n: usize) {
        let ppp = ctx.pixels_per_point();
        let wa = work_area(ctx);
        let wa = Rect::from_min_max(pos2(wa.min.x / ppp, wa.min.y / ppp), pos2(wa.max.x / ppp, wa.max.y / ppp));
        let sz = self.size(n);
        let pos = match self.mode {
            Mode::Strip => self.cfg.pos.map(|(x, y)| pos2(x, y)).unwrap_or(pos2(wa.center().x - sz.x / 2.0, wa.max.y - sz.y - 8.0)),
            Mode::Compact if crate::platform::TRAY_ON_TOP => pos2(wa.max.x - sz.x - 12.0, wa.min.y + 8.0),
            Mode::Menu if crate::platform::TRAY_ON_TOP => pos2(self.menu_at.x / ppp - sz.x / 2.0, wa.min.y + 6.0),
            Mode::Compact => pos2(wa.max.x - sz.x - 12.0, wa.max.y - sz.y - 12.0),
            Mode::Menu => pos2(self.menu_at.x / ppp - sz.x / 2.0, wa.max.y - sz.y - 10.0),
            Mode::Settings => pos2(wa.center().x - sz.x / 2.0, wa.center().y - sz.y / 2.0),
            _ => self.cfg.panel_pos.map(|(x, y)| pos2(x, y)).unwrap_or(pos2(wa.max.x - sz.x - 12.0, wa.max.y - sz.y - 12.0)),
        };
        let key = (self.mode, [sz.x as i32, sz.y as i32, pos.x as i32, pos.y as i32]);
        if self.applied == Some(key) { return; }
        let first_show = self.applied.map(|a| a.0) != Some(self.mode);
        self.applied = Some(key);
        if self.mode == Mode::Hidden {
            // keep the window alive (an invisible window gets no updates on Windows), just park it off-screen
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(1.0, 1.0)));
            // Windows: park off-screen. macOS stops updating off-screen windows (then tray clicks die),
            // so there it stays on screen as a single transparent pixel.
            let park = if cfg!(target_os = "macos") { pos2(wa.min.x, wa.min.y) } else { pos2(-32000.0, -32000.0) };
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(park));
            return;
        }
        crate::log(&format!("show {:?} size {sz:?} pos {pos:?} ppp {ppp}", self.mode));
        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.mode == Mode::Settings { egui::WindowLevel::Normal } else { egui::WindowLevel::AlwaysOnTop }));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(sz));
        if first_show {
            // keep it on screen if the saved spot is off (monitor changed etc.)
            let pos = pos2(pos.x.clamp(wa.min.x, (wa.max.x - sz.x).max(wa.min.x)), pos.y.clamp(wa.min.y, (wa.max.y - sz.y).max(wa.min.y)));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
            self.placed = Some((self.mode, pos, Instant::now()));
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        if first_show { ctx.send_viewport_cmd(ViewportCommand::Focus); self.was_focused = false; }
    }

    /// remember where the user dragged the strip / panel
    fn track_drag(&mut self, ctx: &egui::Context) {
        let Some((m, placed, at)) = self.placed else { return };
        if m != self.mode || at.elapsed().as_millis() < 800 || matches!(m, Mode::Hidden | Mode::Compact | Mode::Menu | Mode::Settings) { return; }
        let Some(r) = ctx.input(|i| i.viewport().outer_rect) else { return };
        if (r.min - placed).length() < 3.0 { return; }
        self.placed = Some((m, r.min, Instant::now()));
        let p = Some((r.min.x, r.min.y));
        if m == Mode::Strip { self.cfg.pos = p } else { self.cfg.panel_pos = p }
        self.cfg.save();
    }

    fn handle_events(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            if let Ev::Tray(t) = &e { if !matches!(t, TrayIconEvent::Move { .. }) { crate::log(&format!("tray {t:?}")); } }
            match e {
                Ev::Tray(TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) => {
                    self.mode = if self.mode == Mode::Compact { self.base } else { Mode::Compact };
                }
                Ev::Tray(TrayIconEvent::Click { button: MouseButton::Right, button_state: MouseButtonState::Up, position, .. }) => {
                    self.menu_at = pos2(position.x as f32, position.y as f32);
                    self.mode = if self.mode == Mode::Menu { self.base } else { Mode::Menu };
                    self.applied = None;
                }
                Ev::Menu(m) => {
                    if m.id == self.ids[0] { self.mode = Mode::Overview }
                    else if m.id == self.ids[1] {
                        self.cfg.strip = !self.cfg.strip; self.cfg.save();
                        self.base = if self.cfg.strip { Mode::Strip } else { Mode::Hidden }; self.mode = self.base;
                    }
                    else if m.id == self.ids[2] { history::open(&self.st) }
                    else if m.id == self.ids[3] { self.open_settings() }
                    else if m.id == self.ids[4] { std::process::exit(0) }
                }
                _ => {}
            }
        }
    }

    fn update_tray(&mut self, st: &[Station]) {
        let Some(p) = &self.painter else { return };
        let Some(s) = st.get(Self::main_idx(st)) else { return };
        let v = model::view(s);
        let has = !s.q.is_empty();
        let online = s.online && has;
        let src_tip = match v.source {
            Source::Grid => crate::tf!("Живить мережа · {:.0} В", "Powered by the grid · {:.0} V", v.ac_in_v.unwrap_or(0.0)),
            Source::Sun => crate::tf!("Заряджається від сонця · {:.0} W", "Charging from solar · {:.0} W", v.sun),
            Source::Both => crate::tf!("Мережа + сонце {:.0} W", "Grid + solar {:.0} W", v.sun),
            Source::None => crate::t!("Світла немає — працює від батарей", "Power outage — running on batteries").into(),
            Source::Unknown => crate::t!("Джерело невідоме", "Source unknown").into(),
        };
        let tip = crate::tf!("{}: {:.0}% · вихід {:.0} W\nякщо зникне світло — вистачить на {}", "{}: {:.0}% · output {:.0} W\nif the power goes out — lasts {}", s.name, v.soc, v.wout, fmt_min(v.left_min));
        let key = format!("{:.0}|{:?}|{online}|{tip}|{src_tip}", v.soc, v.source);
        if key == self.last_tray { return; }
        self.last_tray = key;
        let (main_i, second_i) = p.render(&self.cfg.tray_style, if has { Some(v.soc) } else { None }, v.source, online);
        if let Some(t) = &self.tray_chg {
            let _ = t.set_icon(Some(main_i));
            let _ = t.set_tooltip(Some(&tip));
        }
        if let Some(t) = &self.tray_src {
            if let Some(i) = second_i { let _ = t.set_icon(Some(i)); }
            let _ = t.set_tooltip(Some(&src_tip));
        }
    }

    fn outage(&mut self, st: &[Station]) {
        let Some(s) = st.get(Self::main_idx(st)) else { return };
        let v = model::view(s);
        if v.grid == Some(false) && s.online {
            if !self.outage_on {
                // when did it start? the last moment history saw mains power (unknown if the widget wasn't running)
                self.outage_on = true;
                self.outage_since = history::last_grid_on(&s.sn).filter(|t| store::ms() as u64 / 1000 - t < 3 * 24 * 3600);
            }
            if !self.outage_dismissed && matches!(self.mode, Mode::Hidden | Mode::Strip) { self.mode = Mode::Outage; }
        } else if v.grid == Some(true) {
            self.outage_on = false;
            self.outage_since = None;
            self.outage_dismissed = false;
            if self.mode == Mode::Outage { self.mode = self.base; }
        }
    }
}

// ---------- drawing helpers ----------
fn card(ui: &Ui, r: Rect, c: Color32) { ui.painter().rect_filled(r, CornerRadius::same(12), c); }
fn text(ui: &Ui, p: Pos2, a: Align2, t: impl ToString, f: FontId, c: Color32) -> Rect { ui.painter().text(p, a, t.to_string(), f, c) }
fn bar(ui: &Ui, r: Rect, pct: f64, c: Color32) {
    let cr = CornerRadius::same((r.height() / 2.0) as u8);
    ui.painter().rect_filled(r, cr, Color32::from_rgb(46, 49, 56));
    let mut f = r;
    f.set_width(r.width() * (pct.clamp(0.0, 100.0) / 100.0) as f32);
    ui.painter().rect_filled(f, cr, c);
}
fn ring(ui: &Ui, c: Pos2, rad: f32, pct: f64, col: Color32, w: f32) {
    ui.painter().circle_stroke(c, rad, Stroke::new(w, Color32::from_rgb(46, 49, 56)));
    let n = 90;
    let end = (pct.clamp(0.0, 100.0) / 100.0) as f32 * std::f32::consts::TAU;
    let pts: Vec<Pos2> = (0..=n).map(|i| {
        let a = -std::f32::consts::FRAC_PI_2 + end * i as f32 / n as f32;
        c + vec2(a.cos(), a.sin()) * rad
    }).collect();
    if pct > 0.5 { ui.painter().add(egui::Shape::line(pts, Stroke::new(w, col))); }
}
fn button(ui: &mut Ui, r: Rect, label: &str, id: &str) -> bool {
    let resp = ui.interact(r, ui.id().with(id), Sense::click());
    let c = if resp.hovered() { Color32::from_rgb(46, 49, 56) } else { CARD };
    ui.painter().rect_filled(r, CornerRadius::same(8), c);
    text(ui, r.center(), Align2::CENTER_CENTER, label, font(13.0), FG);
    resp.clicked()
}
/// Labelled button with a Fluent icon (history etc.), returns clicked.
fn icon_button(ui: &mut Ui, r: Rect, ic: &str, label: &str, id: &str) -> bool {
    let resp = ui.interact(r, ui.id().with(id), Sense::click());
    let c = if resp.hovered() { Color32::from_rgb(46, 49, 56) } else { CARD };
    ui.painter().rect_filled(r, CornerRadius::same(8), c);
    let t = text(ui, pos2(r.min.x + 30.0, r.center().y), Align2::LEFT_CENTER, label, font(12.5), FG);
    text(ui, pos2(r.min.x + 16.0, r.center().y), Align2::CENTER_CENTER, ic, icon(13.0), FG);
    let _ = t;
    resp.clicked()
}
fn src_line(v: &View) -> (String, Color32) {
    match v.source {
        Source::Grid => (crate::tf!("⚡ мережа {:.0} В · {:.0} Гц", "⚡ grid {:.0} V · {:.0} Hz", v.ac_in_v.unwrap_or(0.0), v.ac_in_hz.unwrap_or(0.0)), BLUE),
        Source::Both => (crate::tf!("⚡ мережа + ☀ сонце {:.0} W", "⚡ grid + ☀ solar {:.0} W", v.sun), BLUE),
        Source::Sun => (crate::tf!("☀ сонце {:.0} W", "☀ solar {:.0} W", v.sun), ORANGE),
        Source::None => (crate::t!("✖ світла немає", "✖ power outage").into(), RED),
        Source::Unknown => (crate::t!("джерело невідоме", "source unknown").into(), DIM),
    }
}
fn err_text(b: &model::Battery) -> String {
    let mut s = crate::tf!("{}: помилка {} (allErrCode {}). EcoFlow не публікує розшифровку кодів. ", "{}: error {} (allErrCode {}). EcoFlow does not publish what the codes mean. ", b.name, b.err, b.all_err);
    let ok = b.min_temp.map(|t| t > 0.0).unwrap_or(true) && b.temp.map(|t| t < 45.0).unwrap_or(true) && b.cell_spread.map(|s| s < 50.0).unwrap_or(true);
    s += if ok {
        crate::t!("Датчики в нормі — найімовірніше контакт кабелю або збій зв'язку. Перепідключи кабель; якщо не зникне — підтримка EcoFlow.", "Sensors look normal — most likely a cable contact or a communication glitch. Reconnect the cable; if it stays, contact EcoFlow support.")
    } else {
        crate::t!("Частина показників поза нормою — перевір у застосунку і звернись у підтримку EcoFlow.", "Some readings are out of range — check the EcoFlow app and contact EcoFlow support.")
    };
    s
}
fn others_line(st: &[Station], main: usize) -> String {
    st.iter().enumerate().filter(|(i, _)| *i != main).map(|(_, o)| {
        if !o.online || o.q.is_empty() { crate::tf!("{} офлайн", "{} offline", o.name) } else { format!("{} {:.0}%", o.name, model::view(o).soc) }
    }).collect::<Vec<_>>().join("  ·  ")
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        if cfg!(target_os = "macos") && self.mode == Mode::Hidden { [0.0; 4] } else { [22.0 / 255.0, 23.0 / 255.0, 27.0 / 255.0, 1.0] }
    }

    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        if !self.rounded { self.rounded = round_corners(); }
        self.track_drag(ctx);
        self.handle_events();
        let st = self.stations();
        self.update_tray(&st);
        self.outage(&st);
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(false);
        if matches!(self.mode, Mode::Compact | Mode::Menu) {
            if focused { self.was_focused = true } else if self.was_focused { self.mode = self.base }
        }
        self.apply_window(ctx, st.len());
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
        if self.mode == Mode::Hidden { return; }

        egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(root, |ui| {
            let full = ui.max_rect();
            ui.painter().rect(full, CornerRadius::ZERO, BG, Stroke::NONE, StrokeKind::Inside);
            let drag = ui.interact(full, ui.id().with("drag"), Sense::click_and_drag());
            if drag.drag_started() { ctx.send_viewport_cmd(ViewportCommand::StartDrag); }
            if self.mode == Mode::Strip && drag.clicked() { self.mode = Mode::Overview; }
            match self.mode {
                Mode::Compact => self.compact(ui, &st, full),
                Mode::Menu => self.menu(ui, full),
                Mode::Overview => self.overview(ui, &st, full),
                Mode::Details(i) => self.details(ui, &st, i, full),
                Mode::Strip => self.strip(ui, &st, full),
                Mode::Outage => self.outage_view(ui, &st, full),
                Mode::Settings => self.settings(ui, full),
                Mode::Hidden => {}
            }
        });
    }
}

impl App {
    fn header(&mut self, ui: &mut Ui, r: Rect, title: &str, back: Option<Mode>) {
        let mut x = r.min.x + 16.0;
        if let Some(to) = back {
            if button(ui, Rect::from_min_size(pos2(x, r.min.y + 12.0), vec2(32.0, 28.0)), "‹", "back") { self.mode = to; }
            x += 42.0;
        }
        text(ui, pos2(x, r.min.y + 26.0), Align2::LEFT_CENTER, title, bold(15.0), FG);
        if self.mode != Mode::Settings
            && button(ui, Rect::from_min_size(pos2(r.max.x - 120.0, r.min.y + 12.0), vec2(30.0, 28.0)), "⚙", "gear") { self.open_settings(); }
        if self.mode != Mode::Settings {
            let hw = if crate::i18n::en() { 84.0 } else { 92.0 };
            let hx = r.max.x - 128.0 - hw - if self.mode == Mode::Overview { 38.0 } else { 0.0 };
            if icon_button(ui, Rect::from_min_size(pos2(hx, r.min.y + 12.0), vec2(hw, 28.0)), crate::platform::ICONS.history,
                           crate::t!("Історія", "History"), "hist") { history::open(&self.st); }
        }
        if self.mode != Mode::Settings
            && button(ui, Rect::from_min_size(pos2(r.max.x - 82.0, r.min.y + 12.0), vec2(30.0, 28.0)), "⤡", "mini") { self.mode = Mode::Compact; }
        if button(ui, Rect::from_min_size(pos2(r.max.x - 44.0, r.min.y + 12.0), vec2(30.0, 28.0)), "✕", "close") {
            if self.mode == Mode::Settings && !self.cfg.configured() { std::process::exit(0); }
            self.mode = self.base;
        }
    }

    fn menu(&mut self, ui: &mut Ui, r: Rect) {
        let strip_on = self.cfg.strip;
        let items: [(&str, &str, u8); 5] = [
            (crate::platform::ICONS.widget, crate::t!("Віджет", "Widget"), 0), (crate::platform::ICONS.strip, if strip_on { crate::t!("Сховати смужку", "Hide strip") } else { crate::t!("Смужка над панеллю задач", "Strip above the taskbar") }, 1),
            (crate::platform::ICONS.history, crate::t!("Історія", "History"), 2), (crate::platform::ICONS.settings, crate::t!("Налаштування", "Settings"), 3), (crate::platform::ICONS.power, crate::t!("Закрити віджет", "Close widget"), 4),
        ];
        ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(44, 44, 46));
        let mut y = r.min.y + 6.0;
        for (i, (ic, label, id)) in items.iter().enumerate() {
            if i == 2 || i == 4 {
                ui.painter().hline((r.min.x + 4.0)..=(r.max.x - 4.0), y + 3.0, Stroke::new(1.0, Color32::from_rgb(64, 64, 66)));
                y += 7.0;
            }
            let row = Rect::from_min_size(pos2(r.min.x + 5.0, y), vec2(r.width() - 10.0, 40.0));
            let resp = ui.interact(row, ui.id().with(("menu", i)), Sense::click());
            if resp.hovered() { ui.painter().rect_filled(row, CornerRadius::same(5), Color32::from_rgb(58, 58, 61)); }
            text(ui, pos2(row.min.x + 18.0, row.center().y), Align2::LEFT_CENTER, ic, icon(16.0), FG);
            text(ui, pos2(row.min.x + 50.0, row.center().y), Align2::LEFT_CENTER, label, font(14.0), FG);
            if resp.clicked() {
                match id {
                    0 => self.mode = Mode::Overview,
                    1 => { self.cfg.strip = !self.cfg.strip; self.cfg.save(); self.base = if self.cfg.strip { Mode::Strip } else { Mode::Hidden }; self.mode = self.base; }
                    2 => { history::open(&self.st); self.mode = self.base; }
                    3 => self.open_settings(),
                    _ => std::process::exit(0),
                }
            }
            y += 42.0;
        }
    }

    fn compact(&mut self, ui: &mut Ui, st: &[Station], r: Rect) {
        let main = Self::main_idx(st);
        let Some(s) = st.get(main) else { return };
        let v = model::view(s);
        let x0 = r.min.x + 18.0;
        let x1 = r.max.x - 18.0;
        text(ui, pos2(x0, r.min.y + 30.0), Align2::LEFT_CENTER, &s.name, bold(15.0), FG);
        text(ui, pos2(x1 - 74.0, r.min.y + 30.0), Align2::RIGHT_CENTER, format!("{:.0}%", v.soc), bold(28.0), level(v.soc));
        if button(ui, Rect::from_min_size(pos2(x1 - 66.0, r.min.y + 16.0), vec2(30.0, 28.0)), "⚙", "gear_c") { self.open_settings(); }
        if icon_button(ui, Rect::from_min_size(pos2(x0, r.min.y + 192.0), vec2(if crate::i18n::en() { 84.0 } else { 92.0 }, 28.0)),
                       crate::platform::ICONS.history, crate::t!("Історія", "History"), "hist_c") { history::open(&self.st); }
        if button(ui, Rect::from_min_size(pos2(x1 - 28.0, r.min.y + 16.0), vec2(30.0, 28.0)), "⤢", "expand") { self.mode = Mode::Overview; }
        bar(ui, Rect::from_min_max(pos2(x0, r.min.y + 56.0), pos2(x1, r.min.y + 62.0)), v.soc, level(v.soc));
        let (sl, sc) = src_line(&v);
        text(ui, pos2(x0, r.min.y + 84.0), Align2::LEFT_CENTER, sl, font(13.0), sc);
        text(ui, pos2(x1, r.min.y + 84.0), Align2::RIGHT_CENTER, format!("▲{:.0}  ▼{:.0} W", v.win, v.wout), font(13.0), DIM);
        let left = if v.source == Source::None { crate::tf!("Світла немає — вистачить на {}", "Power outage — lasts {}", fmt_min(v.left_min)) }
                   else { crate::tf!("Якщо зникне світло — вистачить на {}", "If the power goes out — lasts {}", fmt_min(v.left_min)) };
        text(ui, pos2(x0, r.min.y + 110.0), Align2::LEFT_CENTER, left, bold(13.0), if v.source == Source::None { RED } else { FG });
        // every battery pack (station + extra batteries)
        if v.batteries.len() > 1 {
            let mut bx = x0;
            for b in &v.batteries {
                let p = b.soc.unwrap_or(0.0);
                let col = if b.err != 0 { RED } else { level(p) };
                let t = text(ui, pos2(bx, r.min.y + 134.0), Align2::LEFT_CENTER, format!("{}{} ", if b.err != 0 { "⚠ " } else { "" }, b.name), font(12.0), DIM);
                let t2 = text(ui, pos2(t.max.x, r.min.y + 134.0), Align2::LEFT_CENTER, format!("{:.0}%", p), bold(12.0), col);
                bx = t2.max.x + 14.0;
            }
        } else if let Some(b) = v.batteries.iter().find(|b| b.err != 0) {
            text(ui, pos2(x0, r.min.y + 134.0), Align2::LEFT_CENTER, crate::tf!("⚠ {}: помилка {}", "⚠ {}: error {}", b.name, b.err), font(12.0), RED);
        }
        ui.painter().hline(x0..=x1, r.min.y + 156.0, Stroke::new(1.0, LINE));
        text(ui, pos2(x0, r.min.y + 178.0), Align2::LEFT_CENTER, others_line(st, main), font(12.0), DIM);
        text(ui, pos2(x1, r.min.y + 206.0), Align2::RIGHT_CENTER, crate::t!("⤢ — розгорнути", "⤢ — expand"), font(11.0), Color32::from_rgb(110, 113, 120));
    }

    fn overview(&mut self, ui: &mut Ui, st: &[Station], r: Rect) {
        self.header(ui, r, "EcoFlow", None);
        if button(ui, Rect::from_min_size(pos2(r.max.x - 158.0, r.min.y + 12.0), vec2(30.0, 28.0)), "▭", "strip") {
            self.cfg.strip = true; self.cfg.save(); self.base = Mode::Strip; self.mode = Mode::Strip;
        }
        let x0 = r.min.x + 16.0;
        let w = r.width() - 32.0;
        let cols = st.len().clamp(1, 3);
        let cw = (w - 10.0 * (cols as f32 - 1.0)) / cols as f32;
        let mut y = r.min.y + 54.0;
        for (i, s) in st.iter().enumerate() {
            let col = i % cols;
            if i > 0 && col == 0 { y += 156.0; }
            let cr = Rect::from_min_size(pos2(x0 + col as f32 * (cw + 10.0), y), vec2(cw, 146.0));
            let resp = ui.interact(cr, ui.id().with(("ring", i)), Sense::click());
            card(ui, cr, if resp.hovered() { Color32::from_rgb(40, 43, 50) } else { CARD });
            let v = model::view(s);
            let on = s.online && !s.q.is_empty();
            let c = cr.center_top() + vec2(0.0, 52.0);
            ring(ui, c, if cols == 1 { 40.0 } else { 36.0 }, if s.q.is_empty() { 0.0 } else { v.soc }, if on { level(v.soc) } else { DIM }, 7.0);
            text(ui, c, Align2::CENTER_CENTER, if s.q.is_empty() { "—".to_string() } else { format!("{:.0}%", v.soc) }, bold(20.0), if on { FG } else { DIM });
            text(ui, cr.center_top() + vec2(0.0, 108.0), Align2::CENTER_CENTER, &s.name, bold(12.0), if on { FG } else { DIM });
            let sub = if s.q.is_empty() { if s.error.is_some() { crate::t!("немає доступу", "no access").to_string() } else { "…".to_string() } }
                else if !s.online { crate::t!("офлайн", "offline").into() }
                else if v.wout > 5.0 { format!("▼ {:.0} W", v.wout) }
                else if v.win > 5.0 { format!("▲ {:.0} W", v.win) }
                else { crate::t!("простій", "idle").into() };
            text(ui, cr.center_top() + vec2(0.0, 128.0), Align2::CENTER_CENTER, sub, font(11.0), DIM);
            if resp.clicked() { self.mode = Mode::Details(i); }
        }
        y += 156.0;
        let main = Self::main_idx(st);
        if let Some(s) = st.get(main) {
            let v = model::view(s);
            let (sl, sc) = src_line(&v);
            let cr = Rect::from_min_size(pos2(x0, y), vec2(w, 92.0));
            card(ui, cr, CARD);
            text(ui, cr.right_top() + vec2(-14.0, 18.0), Align2::RIGHT_CENTER, sl.split('·').next().unwrap_or("").trim(), font(12.0), sc);
            text(ui, cr.min + vec2(14.0, 18.0), Align2::LEFT_CENTER, if v.source == Source::None { crate::t!("Світла немає — заряду вистачить на", "Power outage — the charge will last") } else { crate::t!("Якщо зникне світло — вистачить на", "If the power goes out — lasts") }, font(12.0), if v.source == Source::None { RED } else { DIM });
            text(ui, cr.min + vec2(14.0, 48.0), Align2::LEFT_CENTER, fmt_min(v.left_min), bold(26.0), FG);
            text(ui, cr.min + vec2(14.0, 76.0), Align2::LEFT_CENTER, crate::tf!("{} при {:.0} W · {:.1} кВт·год", "{} at {:.0} W · {:.1} kWh", s.name, v.wout, v.wh / 1000.0), font(11.0), DIM);
            y += 102.0;
            if let Some(b) = v.batteries.iter().find(|b| b.err != 0) {
                let er = Rect::from_min_size(pos2(x0, y), vec2(w, 34.0));
                card(ui, er, ERRBG);
                text(ui, er.left_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, crate::tf!("⚠ {}: помилка {}", "⚠ {}: error {}", b.name, b.err), font(12.0), RED);
                text(ui, er.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, crate::t!("деталі ›", "details ›"), font(12.0), DIM);
                if ui.interact(er, ui.id().with("errbar"), Sense::click()).clicked() { self.mode = Mode::Details(main); }
            }
        }
    }

    fn details(&mut self, ui: &mut Ui, st: &[Station], i: usize, r: Rect) {
        let Some(s) = st.get(i) else { self.mode = Mode::Overview; return };
        let v = model::view(s);
        let title = if v.chem.is_empty() { s.name.clone() } else { format!("{}  ·  {}", s.name, v.chem) };
        self.header(ui, r, &title, Some(Mode::Overview));
        let x0 = r.min.x + 20.0;
        let x1 = r.max.x - 20.0;
        let top = r.min.y + 56.0;
        if s.q.is_empty() {
            text(ui, pos2(x0, top + 30.0), Align2::LEFT_CENTER, s.error.clone().unwrap_or(crate::t!("Немає даних", "No data").into()), font(13.0), RED);
            return;
        }
        // flow diagram
        let c = pos2(r.center().x, top + 120.0);
        let grid_p = pos2(x0 + 60.0, top + 50.0);
        let sun_p = pos2(x0 + 60.0, top + 190.0);
        let home_p = pos2(x1 - 60.0, top + 120.0);
        let lw = |on: bool, col: Color32| Stroke::new(3.0, if on { col } else { LINE });
        ui.painter().line_segment([grid_p + vec2(40.0, 0.0), c], lw(v.grid == Some(true) && v.win > 5.0, BLUE));
        ui.painter().line_segment([sun_p + vec2(40.0, 0.0), c], lw(v.sun > 5.0, ORANGE));
        ui.painter().line_segment([c, home_p - vec2(44.0, 0.0)], lw(v.wout > 5.0, YEL));
        ui.painter().circle_filled(c, 50.0, Color32::from_rgb(29, 32, 38));
        ring(ui, c, 50.0, v.soc, level(v.soc), 4.0);
        text(ui, c - vec2(0.0, 6.0), Align2::CENTER_CENTER, format!("{:.0}%", v.soc), bold(24.0), FG);
        let state = if v.grid == Some(true) && (v.win - v.wout).abs() < 30.0 { crate::t!("байпас", "bypass") }
            else if v.win > v.wout + 30.0 { crate::t!("заряджається", "charging") }
            else if v.wout > 5.0 { crate::t!("розряджається", "discharging") } else { crate::t!("простій", "idle") };
        text(ui, c + vec2(0.0, 18.0), Align2::CENTER_CENTER, state, font(11.0), DIM);
        let node = |ui: &Ui, p: Pos2, right: bool, lab: &str, val: String, sub: String, col: Color32| {
            let (a, dx) = if right { (Align2::RIGHT_CENTER, 40.0) } else { (Align2::LEFT_CENTER, -40.0) };
            text(ui, p + vec2(dx, -26.0), a, lab, bold(11.0), col);
            text(ui, p + vec2(dx, -4.0), a, val, bold(20.0), FG);
            text(ui, p + vec2(dx, 18.0), a, sub, font(11.0), DIM);
        };
        let gsub = v.ac_in_v.map(|a| crate::tf!("{a:.0} В · {:.0} Гц", "{a:.0} V · {:.0} Hz", v.ac_in_hz.unwrap_or(0.0))).unwrap_or_default();
        node(ui, grid_p, false, crate::t!("МЕРЕЖА", "GRID"), if v.grid == Some(false) { crate::t!("немає", "none").into() } else { format!("{:.0} W", (v.win - v.sun).max(0.0)) },
             gsub, if v.grid == Some(false) { RED } else { BLUE });
        node(ui, sun_p, false, crate::t!("СОНЦЕ", "SOLAR"), format!("{:.0} W", v.sun), if v.sun > 5.0 { crate::t!("заряджає", "charging").into() } else { crate::t!("панелі не дають", "no solar input").into() }, ORANGE);
        let osub = v.out_v.map(|o| crate::tf!("{o:.0} В · {:.1} А", "{o:.0} V · {:.1} A", v.out_a.unwrap_or(0.0))).unwrap_or_default();
        node(ui, home_p, true, crate::t!("ВИХІД", "OUTPUT"), format!("{:.0} W", v.wout), osub, YEL);
        // cards
        let y = top + 250.0;
        let cw = (x1 - x0 - 20.0) / 3.0;
        let ports = v.ports.iter().map(|(n, on, w)| match on {
            Some(false) => format!("{n} ○"),
            _ => if *w > 0.0 { format!("{n} {w:.0}W") } else { format!("{n} ●") },
        }).collect::<Vec<_>>().join("  ");
        let grid_txt = v.ac_in_v.map(|a| if a > 100.0 { crate::tf!("{a:.0} В", "{a:.0} V") } else { crate::t!("немає", "none").into() }).unwrap_or("—".into());
        let cards = [(if v.source == Source::None { crate::t!("Вистачить на", "Lasts") } else { crate::t!("Якщо зникне світло", "If the power goes out") }, fmt_min(v.left_min)), (crate::t!("Виходи", "Outputs"), ports), (crate::t!("Мережа", "Grid"), grid_txt)];
        for (k, (l, val)) in cards.iter().enumerate() {
            let cr = Rect::from_min_size(pos2(x0 + k as f32 * (cw + 10.0), y), vec2(cw, 58.0));
            card(ui, cr, CARD);
            text(ui, cr.min + vec2(12.0, 16.0), Align2::LEFT_CENTER, l, font(11.0), DIM);
            text(ui, cr.min + vec2(12.0, 38.0), Align2::LEFT_CENTER, val, bold(if k == 1 { 11.0 } else { 15.0 }), FG);
        }
        // battery table
        let mut ty = y + 84.0;
        let head = format!("{:<13}{:>7}{:>7}{:>6}{:>6}{:>8}", "", crate::t!("заряд", "charge"), crate::t!("цикли", "cycles"), crate::t!("стан", "health"), crate::t!("темп", "temp"), crate::t!("потік", "flow"));
        text(ui, pos2(x0, ty), Align2::LEFT_CENTER, head, mono(12.0), DIM);
        for (bi, b) in v.batteries.iter().enumerate() {
            ty += 24.0;
            let o = |x: Option<f64>, suf: &str| x.map(|x| format!("{x:.0}{suf}")).unwrap_or("—".into());
            let flow = if b.watts > 15.0 { format!("+{:.0}W", b.watts) } else if b.watts < -15.0 { format!("{:.0}W", b.watts) } else { "—".into() };
            let name = if b.err != 0 { format!("⚠ {}", b.name) } else { b.name.to_string() };
            let col = if b.err != 0 { RED } else if b.watts > 15.0 { GREEN } else if b.watts < -15.0 { YEL } else { FG };
            let row = Rect::from_min_size(pos2(x0 - 6.0, ty - 11.0), vec2(x1 - x0 + 12.0, 22.0));
            let resp = ui.interact(row, ui.id().with(("bat", bi)), Sense::click());
            if resp.hovered() && b.err != 0 { ui.painter().rect_filled(row, CornerRadius::same(4), CARD); }
            let line = format!("{:<13}{:>7}{:>7}{:>6}{:>6}{:>8}", name, o(b.soc, "%"), o(b.cycles, ""), o(b.soh, "%"), o(b.temp, "°"), flow);
            text(ui, pos2(x0, ty), Align2::LEFT_CENTER, line, mono(12.0), col);
            if resp.clicked() && b.err != 0 { self.open_err = if self.open_err == Some((i, bi)) { None } else { Some((i, bi)) }; }
        }
        ty += 30.0;
        if let Some(b) = v.batteries.iter().find(|b| b.min_temp.map(|t| t <= 5.0).unwrap_or(false)) {
            text(ui, pos2(x0, ty), Align2::LEFT_CENTER, crate::tf!("❄ {}: {:.0}° — при 0° заряд зупиниться", "❄ {}: {:.0}° — charging stops at 0°", b.name, b.min_temp.unwrap_or(0.0)), font(12.0), YEL);
            ty += 24.0;
        }
        let open = self.open_err.filter(|(si, _)| *si == i).and_then(|(_, bi)| v.batteries.get(bi));
        if let Some(b) = open {
            let er = Rect::from_min_size(pos2(x0, ty - 8.0), vec2(x1 - x0, 90.0));
            card(ui, er, ERRBG);
            let g = ui.painter().layout(err_text(b), font(12.0), Color32::from_rgb(255, 190, 190), er.width() - 24.0);
            ui.painter().galley(er.min + vec2(12.0, 10.0), g, FG);
        } else if v.batteries.iter().any(|b| b.err != 0) {
            text(ui, pos2(x0, ty), Align2::LEFT_CENTER, crate::t!("Клацни на рядок з ⚠, щоб побачити пояснення помилки", "Click a row with ⚠ to see what the error means"), font(11.0), DIM);
            ty += 20.0;
        }
        if open.is_some() { ty += 90.0; }
        ty = self.today_and_controls(ui, s, x0, x1, ty + 6.0);
        // fit the window to the content
        self.details_h = (ty - r.min.y + 12.0).max(300.0).round();
    }

    /// "Сьогодні" energy line + controls (outputs, charge limits, AC charge speed). Returns the new y.
    fn today_and_controls(&mut self, ui: &mut Ui, s: &Station, x0: f32, x1: f32, mut y: f32) -> f32 {
        use crate::control::{self, Cmd};
        if let Some((e, exact)) = history::energy_today(&s.sn, &s.q) {
            let k = |wh: f64| format!("{:.1}", wh / 1000.0);
            let t = crate::tf!("Сьогодні: від мережі {} · від сонця {} · віддано {} кВт·год{}", "Today: from grid {} · from solar {} · delivered {} kWh{}", k(e[0]), k(e[1]), k(e[2]),
                            if exact { "" } else { crate::t!("  (поки віджет працює)", "  (while the widget runs)") });
            text(ui, pos2(x0, y + 8.0), Align2::LEFT_CENTER, t, font(12.5), DIM);
            y += 30.0;
        }
        // result of the last command
        if let Some(rx) = &self.ctl_rx {
            if let Ok(res) = rx.try_recv() {
                self.ctl_rx = None;
                self.ctl_msg = match res { Ok(m) => (crate::tf!("✓ {m}, станція застосує за кілька секунд", "✓ {m}, the station will apply it in a few seconds"), true, Some(Instant::now())),
                                           Err(e) => (crate::tf!("Не вдалося: {e}", "Failed: {e}"), false, Some(Instant::now())) };
            }
        }
        if control::family(&s.q).is_none() || !s.online { return y; }
        let cs = control::settings(&s.q, &s.name);
        ui.painter().hline(x0..=x1, y, Stroke::new(1.0, LINE));
        y += 18.0;
        text(ui, pos2(x0, y), Align2::LEFT_CENTER, crate::t!("Керування", "Control"), bold(14.0), FG);
        if let (m, ok, Some(t)) = &self.ctl_msg {
            if t.elapsed().as_secs() < 8 { text(ui, pos2(x1, y), Align2::RIGHT_CENTER, m, font(12.0), if *ok { GREEN } else { RED }); }
        }
        y += 24.0;
        let mut cmd: Option<Cmd> = None;
        // output toggles
        let mut bx = x0;
        for (label, state, key) in [(crate::t!("Розетки AC", "AC outlets"), cs.ac, "ac"), ("12V", cs.car, "car")] {
            let Some(on) = state else { continue };
            let w = 170.0;
            let rr = Rect::from_min_size(pos2(bx, y), vec2(w, 36.0));
            let resp = ui.interact(rr, ui.id().with(("tog", key)), Sense::click());
            let confirming = self.confirm_off.as_ref().map(|(k, t)| k == key && t.elapsed().as_secs() < 5).unwrap_or(false);
            let bg = if confirming { Color32::from_rgb(90, 40, 40) } else if on { Color32::from_rgb(24, 70, 44) } else { CARD };
            ui.painter().rect_filled(rr, CornerRadius::same(8), if resp.hovered() { bg.gamma_multiply(1.3) } else { bg });
            let lab = if confirming { crate::t!("Точно вимкнути?", "Turn off for sure?").to_string() } else { format!("{label}: {}", if on { crate::t!("увімк.", "on") } else { crate::t!("вимк.", "off") }) };
            text(ui, rr.center(), Align2::CENTER_CENTER, lab, font(13.0), FG);
            if resp.clicked() && self.ctl_rx.is_none() {
                if on && key == "ac" && !confirming { self.confirm_off = Some((key.to_string(), Instant::now())); }
                else {
                    self.confirm_off = None;
                    cmd = Some(if key == "ac" { Cmd::Ac(!on) } else { Cmd::Car(!on) });
                }
            }
            bx += w + 10.0;
        }
        y += 50.0;
        // sliders: applied when released
        let rows: [(&str, &str, Option<f64>, (f64, f64), &str, fn(u32) -> Cmd); 3] = [
            (crate::t!("Заряджати до", "Charge up to"), "max", cs.max_chg, (50.0, 100.0), "%", Cmd::MaxChg),
            (crate::t!("Не розряджати нижче", "Don't discharge below"), "min", cs.min_dsg, (0.0, 30.0), "%", Cmd::MinDsg),
            (crate::t!("Швидкість заряду від мережі", "AC charging speed"), "chgw", cs.chg_w, cs.chg_w_range, " W", Cmd::AcChgW),
        ];
        for (label, key, cur, (lo, hi), unit, mk) in rows {
            let Some(cur) = cur else { continue };
            let id = format!("{}:{key}", s.sn);
            let mut v = *self.sliders.get(&id).unwrap_or(&(cur as f32));
            text(ui, pos2(x0, y + 12.0), Align2::LEFT_CENTER, label, font(13.0), FG);
            let sr = Rect::from_min_max(pos2(x0 + 210.0, y), pos2(x1 - 70.0, y + 24.0));
            let step = if unit == "%" { 5.0 } else if hi > 1000.0 { 100.0 } else { 10.0 };
            let resp = ui.put(sr, egui::Slider::new(&mut v, lo as f32..=hi as f32).step_by(step).show_value(false));
            text(ui, pos2(x1, y + 12.0), Align2::RIGHT_CENTER, format!("{:.0}{unit}", v), bold(13.0), if (v as f64 - cur).abs() > 0.5 { YEL } else { FG });
            if resp.dragged() || resp.changed() { self.sliders.insert(id.clone(), v); }
            if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
                if (v as f64 - cur).abs() > 0.5 && self.ctl_rx.is_none() { cmd = Some(mk(v.round() as u32)); }
            }
            // once the station reports the new value, drop the local override
            if !resp.dragged() && self.sliders.get(&id).map(|x| (*x as f64 - cur).abs() < 0.5).unwrap_or(false) { self.sliders.remove(&id); }
            y += 34.0;
        }
        if let Some(c) = cmd {
            let (tx, rx) = channel();
            let (cfg, st, sn) = (self.cfg.clone(), self.st.clone(), s.sn.clone());
            std::thread::spawn(move || { let _ = tx.send(control::send(&cfg, &st, &sn, c)); });
            self.ctl_rx = Some(rx);
            self.ctl_msg = (crate::t!("Надсилаю…", "Sending…").into(), true, Some(Instant::now()));
        }
        y
    }

    fn strip(&mut self, ui: &mut Ui, st: &[Station], r: Rect) {
        if button(ui, Rect::from_min_size(pos2(r.max.x - 38.0, r.center().y - 13.0), vec2(28.0, 26.0)), "⚙", "gear_s") { self.open_settings(); }
        let mut x = r.min.x + 14.0;
        let cy = r.center().y;
        for (i, s) in st.iter().enumerate() {
            let v = model::view(s);
            let on = s.online && !s.q.is_empty();
            if i > 0 { ui.painter().vline(x - 8.0, (cy - 12.0)..=(cy + 12.0), Stroke::new(1.0, LINE)); }
            let nr = text(ui, pos2(x, cy), Align2::LEFT_CENTER, &s.name, bold(12.0), if on { FG } else { DIM });
            x = nr.max.x + 8.0;
            if on {
                bar(ui, Rect::from_min_size(pos2(x, cy - 3.0), vec2(40.0, 6.0)), v.soc, level(v.soc));
                x += 46.0;
                let pr = text(ui, pos2(x, cy), Align2::LEFT_CENTER, format!("{:.0}%", v.soc), bold(12.0), level(v.soc));
                x = pr.max.x + 18.0;
            } else {
                let pr = text(ui, pos2(x, cy), Align2::LEFT_CENTER, crate::t!("офлайн", "offline"), font(12.0), DIM);
                x = pr.max.x + 18.0;
            }
        }
        if let Some(s) = st.get(Self::main_idx(st)) {
            let v = model::view(s);
            let (sl, sc) = src_line(&v);
            let a = text(ui, pos2(x, cy), Align2::LEFT_CENTER, sl.split('·').next().unwrap_or("").trim(), font(12.0), sc);
            text(ui, pos2(a.max.x + 10.0, cy), Align2::LEFT_CENTER, format!("▼ {:.0} W", v.wout), font(12.0), DIM);
            let errs = v.batteries.iter().filter(|b| b.err != 0).count();
            if errs > 0 { text(ui, pos2(r.max.x - 50.0, cy), Align2::RIGHT_CENTER, format!("⚠ {errs}"), font(12.0), RED); }
        }
    }

    fn outage_view(&mut self, ui: &mut Ui, st: &[Station], r: Rect) {
        let main = Self::main_idx(st);
        let Some(s) = st.get(main) else { return };
        let v = model::view(s);
        let x0 = r.min.x + 24.0;
        let x1 = r.max.x - 24.0;
        let pink = Color32::from_rgb(217, 160, 162);
        ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(26, 15, 16));
        let since = self.outage_since.map(|t| (store::ms() as u64 / 1000).saturating_sub(t) as f64 / 60.0);
        text(ui, pos2(x0, r.min.y + 28.0), Align2::LEFT_CENTER, match since { Some(m) => crate::tf!("✖ СВІТЛА НЕМАЄ  ·  {}", "✖ POWER OUTAGE  ·  {}", fmt_min(Some(m.max(1.0)))), None => crate::t!("✖ СВІТЛА НЕМАЄ", "✖ POWER OUTAGE").to_string() }, bold(13.0), RED);
        text(ui, pos2(x0, r.min.y + 56.0), Align2::LEFT_CENTER, crate::tf!("{} протримає ще", "{} will last another", s.name), font(12.0), pink);
        let big = v.left_min.map(|m| format!("{}:{:02}", (m / 60.0) as i64, (m % 60.0) as i64)).unwrap_or("—".into());
        text(ui, pos2(x0, r.min.y + 104.0), Align2::LEFT_CENTER, big, bold(54.0), FG);
        let sub = if v.left_min.is_some() { crate::tf!("при поточних {:.0} W", "at the current {:.0} W", v.wout) } else { crate::t!("навантаження немає", "no load").into() };
        text(ui, pos2(x0, r.min.y + 146.0), Align2::LEFT_CENTER, sub, font(12.0), pink);
        bar(ui, Rect::from_min_max(pos2(x0, r.min.y + 166.0), pos2(x1, r.min.y + 178.0)), v.soc, level(v.soc));
        text(ui, pos2(x0, r.min.y + 198.0), Align2::LEFT_CENTER, crate::tf!("{:.0}% · {:.1} кВт·год   ▼ {:.0} W", "{:.0}% · {:.1} kWh   ▼ {:.0} W", v.soc, v.wh / 1000.0, v.wout), font(13.0), FG);
        // only loads lower than the current one make sense
        let alt: Vec<String> = [1000.0f64, 500.0, 300.0, 200.0, 100.0].iter().filter(|p| v.wh > 0.0 && **p < v.wout * 0.85).take(2)
            .map(|p| crate::tf!("до {p:.0} W → {}", "to {p:.0} W → {}", fmt_min(Some(v.wh * 0.9 / p * 60.0)))).collect();
        if !alt.is_empty() {
            text(ui, pos2(x0, r.min.y + 226.0), Align2::LEFT_CENTER, crate::tf!("Якщо зменшити навантаження {}", "If you reduce the load {}", alt.join(",  ")), font(12.0), pink);
        }
        text(ui, pos2(x0, r.min.y + 254.0), Align2::LEFT_CENTER, others_line(st, main), font(11.0), DIM);
        if button(ui, Rect::from_min_size(pos2(x1 - 100.0, r.max.y - 50.0), vec2(100.0, 32.0)), crate::t!("Сховати", "Hide"), "hide_out") {
            self.outage_dismissed = true;
            self.mode = self.base;
        }
    }

    fn settings(&mut self, ui: &mut Ui, r: Rect) {
        self.header(ui, r, crate::t!("Налаштування", "Settings"), None);
        let saved_pw = !self.cfg.app_password.is_empty();
        let saved_pass = self.cfg.password().unwrap_or_default();
        let mut save = false;
        let Some(f) = self.form.as_mut() else { return };
        if let Some(rx) = &f.rx {
            if let Ok(res) = rx.try_recv() {
                f.rx = None;
                match res {
                    Ok((h, list)) => {
                        f.host = Some(h);
                        let old: Vec<String> = f.found.iter().map(|x| x.0.clone()).collect();
                        f.found = list.iter().map(|d| {
                            let sn = d["sn"].as_str().unwrap_or("").to_string();
                            let name = d["deviceName"].as_str().or(d["productName"].as_str()).unwrap_or(&sn).to_string();
                            (sn.clone(), name, old.is_empty() || old.contains(&sn), d["online"].as_i64() == Some(1))
                        }).collect();
                        f.status = crate::tf!("Ключі підійшли. Станцій: {}", "Keys OK. Stations: {}", f.found.len());
                    }
                    Err(e) => f.status = crate::tf!("Не вдалося: {e}", "Failed: {e}"),
                }
            }
        }
        if let Some(rx) = &f.app_rx {
            if let Ok(res) = rx.try_recv() {
                f.app_rx = None;
                f.app_status = match res {
                    Ok(list) => {
                        let mut added = 0;
                        for d in &list {
                            let sn = d["sn"].as_str().unwrap_or("").to_string();
                            let on = d["online"].as_i64() == Some(1);
                            if let Some(x) = f.found.iter_mut().find(|x| x.0 == sn) { x.3 = x.3 || on; }
                            else { f.found.push((sn, d["deviceName"].as_str().unwrap_or("").to_string(), true, on)); added += 1; }
                        }
                        if added > 0 { crate::tf!("Вхід успішний. Станцій в акаунті: {} — дивись вкладку «Станції»", "Signed in. Stations in the account: {} — see the “Stations” tab", list.len()) }
                        else { crate::tf!("Вхід успішний. Станцій в акаунті: {}", "Signed in. Stations in the account: {}", list.len()) }
                    }
                    Err(e) => crate::tf!("Не вдалося увійти: {e}", "Failed to sign in: {e}"),
                };
            }
        }
        let inner = r.shrink(1.0);
        let previews = self.previews(ui.ctx());
        let f = self.form.as_mut().unwrap();
        let mut cancel = false;
        // ---- sidebar
        let side = Rect::from_min_max(pos2(inner.min.x, inner.min.y + 56.0), pos2(inner.min.x + 190.0, inner.max.y));
        ui.painter().rect_filled(side, CornerRadius::ZERO, Color32::from_rgb(27, 28, 33));
        let tabs = [(crate::platform::ICONS.stations, crate::t!("Станції", "Stations")), (crate::platform::ICONS.link, crate::t!("Підключення", "Connection")), (crate::platform::ICONS.look, crate::t!("Вигляд", "Appearance")), (crate::platform::ICONS.settings, crate::t!("Загальне", "General")), (crate::platform::ICONS.update, crate::t!("Оновлення", "Updates"))];
        for (i, (ic, name)) in tabs.iter().enumerate() {
            let row = Rect::from_min_size(pos2(side.min.x + 10.0, side.min.y + 8.0 + i as f32 * 46.0), vec2(side.width() - 20.0, 40.0));
            let resp = ui.interact(row, ui.id().with(("tab", i)), Sense::click());
            let sel = f.tab == i as u8;
            if sel || resp.hovered() { ui.painter().rect_filled(row, CornerRadius::same(6), if sel { Color32::from_rgb(45, 47, 54) } else { Color32::from_rgb(36, 38, 44) }); }
            if sel { ui.painter().rect_filled(Rect::from_min_size(row.min + vec2(0.0, 11.0), vec2(3.0, 18.0)), CornerRadius::same(2), BLUE); }
            text(ui, pos2(row.min.x + 16.0, row.center().y), Align2::LEFT_CENTER, ic, icon(16.0), FG);
            text(ui, pos2(row.min.x + 44.0, row.center().y), Align2::LEFT_CENTER, name, font(15.0), FG);
            if resp.clicked() { f.tab = i as u8; }
        }
        // ---- bottom bar
        let bar_r = Rect::from_min_max(pos2(side.max.x, inner.max.y - 64.0), inner.max);
        ui.painter().hline(bar_r.x_range(), bar_r.min.y, Stroke::new(1.0, LINE));
        // ---- content
        let content = Rect::from_min_max(pos2(side.max.x + 28.0, inner.min.y + 64.0), pos2(inner.max.x - 20.0, bar_r.min.y - 8.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            let mut style = (**ui.style()).clone();
            style.visuals = egui::Visuals::dark();
            style.spacing.item_spacing = vec2(10.0, 10.0);
            style.spacing.button_padding = vec2(14.0, 7.0);
            style.spacing.interact_size.y = 34.0;
            style.spacing.icon_width = 20.0;
            style.spacing.icon_width_inner = 12.0;
            for (_, fid) in style.text_styles.iter_mut() { if fid.size < 15.0 { fid.size = 15.0 } }
            style.visuals.widgets.inactive.corner_radius = CornerRadius::same(6);
            style.visuals.widgets.hovered.corner_radius = CornerRadius::same(6);
            style.visuals.widgets.active.corner_radius = CornerRadius::same(6);
            style.visuals.extreme_bg_color = Color32::from_rgb(16, 17, 20);
            ui.set_style(style);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(content.width() - 14.0);
                let h1 = |ui: &mut Ui, t: &str| { ui.label(egui::RichText::new(t).color(FG).font(bold(20.0))); };
                let h2 = |ui: &mut Ui, t: &str| { ui.add_space(6.0); ui.label(egui::RichText::new(t).color(FG).font(bold(15.0))); };
                let note = |ui: &mut Ui, t: &str| { ui.label(egui::RichText::new(t).color(DIM).size(13.5)); };
                let field = |ui: &mut Ui, label: &str, val: &mut String, pw: bool| {
                    ui.label(egui::RichText::new(label).color(DIM).size(13.5));
                    ui.add(egui::TextEdit::singleline(val).password(pw).font(font(15.0)).margin(vec2(12.0, 9.0)).desired_width(f32::INFINITY));
                };
                let status = |ui: &mut Ui, t: &str| {
                    if t.is_empty() { return; }
                    let c = if t.starts_with(crate::t!("Не", "Failed")) { RED } else if t.starts_with(crate::t!("Пере", "Checking")) { DIM } else { GREEN };
                    ui.label(egui::RichText::new(t).color(c).size(14.0));
                };
                match f.tab {
                    0 => {
                        h1(ui, crate::t!("Станції", "Stations"));
                        note(ui, crate::t!("Увімкни ті, що мають бути у віджеті, і розстав порядок стрілками. Перша станція — головна: її заряд на значку в треї, від неї спрацьовує вікно «світла немає».", "Turn on the ones to show in the widget and set the order with the arrows. The first station is the main one: its charge is on the tray icon and it triggers the “power outage” window."));
                        ui.add_space(4.0);
                        if f.found.is_empty() { note(ui, crate::t!("Станцій ще немає — введи ключі на вкладці «Підключення» і натисни «Перевірити ключі».", "No stations yet — sign in on the “Connection” tab (EcoFlow account or developer keys).")); }
                        let n = f.found.len();
                        let mut mv: Option<(usize, usize)> = None;
                        for (i, d) in f.found.iter_mut().enumerate() {
                            egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        let c = if d.2 { FG } else { DIM };
                                        ui.label(egui::RichText::new(format!("{}{}", if i == 0 { "★ " } else { "" }, d.1)).color(c).font(bold(16.0)));
                                        ui.label(egui::RichText::new(if d.3 { crate::t!("● онлайн", "● online") } else { crate::t!("○ офлайн", "○ offline") }).color(if d.3 { GREEN } else { DIM }).size(13.0));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.add_enabled(i + 1 < n, egui::Button::new("▼").min_size(vec2(36.0, 32.0))).clicked() { mv = Some((i, i + 1)); }
                                        if ui.add_enabled(i > 0, egui::Button::new("▲").min_size(vec2(36.0, 32.0))).clicked() { mv = Some((i, i - 1)); }
                                        ui.add_space(12.0);
                                        ui.checkbox(&mut d.2, crate::t!("показувати", "show"));
                                    });
                                });
                            });
                        }
                        if let Some((a, b)) = mv { f.found.swap(a, b); }
                    }
                    1 => {
                        h1(ui, crate::t!("Підключення", "Connection"));
                        h2(ui, crate::t!("Ключі розробника EcoFlow", "EcoFlow developer keys"));
                        egui::CollapsingHeader::new(egui::RichText::new(crate::t!("Де взяти ключі?", "Where do I get the keys?")).color(BLUE).size(14.0)).id_salt("help_keys").show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                note(ui, crate::t!("1. Відкрий", "1. Open"));
                                ui.hyperlink_to("developer-eu.ecoflow.com", "https://developer-eu.ecoflow.com");
                                note(ui, crate::t!("і увійди акаунтом із застосунку EcoFlow.", "and sign in with your EcoFlow app account."));
                            });
                            note(ui, crate::t!("2. «Become a Developer» → заповни заявку (мета — напр. «home monitoring»).", "2. “Become a Developer” → fill in the application (purpose — e.g. “home monitoring”)."));
                            note(ui, crate::t!("3. Дочекайся листа про схвалення (від кількох годин до 1–3 днів).", "3. Wait for the approval email (from a few hours to 1–3 days)."));
                            note(ui, crate::t!("4. Security → «Create» — з'являться Access Key і Secret Key.", "4. Security → “Create” — you get an Access Key and a Secret Key."));
                            note(ui, crate::t!("5. Встав їх сюди й натисни «Перевірити ключі». Secret Key нікому не показуй.", "5. Paste them here and press “Check keys”. Never share the Secret Key."));
                        });
                        field(ui, "Access Key", &mut f.ak, false);
                        field(ui, "Secret Key", &mut f.sk, true);
                        ui.horizontal(|ui| {
                            if ui.button(crate::t!("Перевірити ключі", "Check keys")).clicked() && f.rx.is_none() {
                                let (tx, rx) = channel();
                                let (a, s) = (f.ak.trim().to_string(), f.sk.trim().to_string());
                                std::thread::spawn(move || { let _ = tx.send(crate::api::probe(&a, &s)); });
                                f.rx = Some(rx);
                                f.status = crate::t!("Перевіряю…", "Checking…").into();
                            }
                            status(ui, &f.status);
                        });
                        ui.add_space(10.0);
                        h2(ui, crate::t!("Акаунт EcoFlow", "EcoFlow account"));
                        egui::CollapsingHeader::new(egui::RichText::new(crate::t!("Навіщо це і що вводити?", "Why and what to enter?")).color(BLUE).size(14.0)).id_salt("help_acc").show(ui, |ui| {
                            note(ui, crate::t!("Деякі станції (наприклад RIVER 2 Max) офіційне API не віддає. Їх віджет читає так само, як застосунок EcoFlow на телефоні.", "Some stations (e.g. RIVER 2 Max) are not available via the official API. The widget reads them the same way the EcoFlow phone app does."));
                            note(ui, crate::t!("Введи email і пароль від застосунку. Якщо входиш через Google/Apple — спершу задай пароль у застосунку (Профіль → акаунт).", "Enter the email and password of the EcoFlow app. If you sign in with Google/Apple, set a password in the app first (Profile → account)."));
                            note(ui, crate::t!("Пароль зберігається зашифрованим і працює лише під твоїм користувачем Windows. Якщо всі станції видно через ключі — лиши порожнім.", "The password is stored encrypted and works only for your user on this computer. If all stations are visible via keys, leave it empty."));
                        });
                        field(ui, "Email", &mut f.email, false);
                        field(ui, if saved_pw { crate::t!("Пароль (збережено — залиш порожнім, щоб не міняти)", "Password (saved — leave empty to keep it)") } else { crate::t!("Пароль", "Password") }, &mut f.pw, true);
                        ui.horizontal(|ui| {
                            if ui.button(crate::t!("Перевірити вхід", "Check sign-in")).clicked() && f.app_rx.is_none() {
                                let pw = if f.pw.is_empty() { saved_pass.clone() } else { f.pw.clone() };
                                let (tx, rx) = channel();
                                let e = f.email.trim().to_string();
                                std::thread::spawn(move || { let _ = tx.send(crate::api::app_login(&e, &pw).and_then(|(t, _)| crate::api::app_devices(&t))); });
                                f.app_rx = Some(rx);
                                f.app_status = crate::t!("Перевіряю…", "Checking…").into();
                            }
                            status(ui, &f.app_status);
                        });
                    }
                    2 => {
                        h1(ui, crate::t!("Вигляд", "Appearance"));
                        h2(ui, crate::t!("Значок у треї", "Tray icon"));
                        note(ui, crate::t!("Приклади на фоні твоєї панелі задач: мережа 99% · сонце 76% · світла немає 34%", "Examples on your taskbar background: grid 99% · solar 76% · outage 34%"));
                        for (k, (code, label)) in crate::icons::styles().iter().enumerate() {
                            let sel = f.style == *code;
                            let resp = egui::Frame::new().fill(if sel { Color32::from_rgb(30, 44, 64) } else { CARD })
                                .stroke(Stroke::new(1.0, if sel { BLUE } else { Color32::TRANSPARENT }))
                                .corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.radio_value(&mut f.style, code.to_string(), "");
                                    if let Some(set) = previews.get(k) {
                                        egui::Frame::new().fill(if crate::icons::light_taskbar() { Color32::from_rgb(222, 230, 240) } else { Color32::from_rgb(32, 32, 32) }).corner_radius(CornerRadius::same(6)).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            for (a, b) in set {
                                                ui.image((a.id(), vec2(30.0, 30.0)));
                                                if let Some(b) = b { ui.image((b.id(), vec2(30.0, 30.0))); }
                                                ui.add_space(8.0);
                                            }
                                        });
                                    }
                                    ui.label(egui::RichText::new(*label).color(FG).size(14.0));
                                });
                            }).response;
                            if ui.interact(resp.rect, ui.id().with(("style", k)), Sense::click()).clicked() { f.style = code.to_string(); }
                        }
                        h2(ui, crate::t!("Смужка над панеллю задач", "Strip above the taskbar"));
                        ui.checkbox(&mut f.strip, crate::t!("Показувати смужку з усіма станціями", "Show a strip with all stations"));
                    }
                    4 => {
                        h1(ui, crate::t!("Оновлення", "Updates"));
                        if let Some(rx) = &f.upd_rx {
                            if let Ok(res) = rx.try_recv() {
                                f.upd_rx = None;
                                match res {
                                    Ok(Some((v, url, notes))) => {
                                        f.upd = crate::tf!("Є нова версія {v}{}", "New version {v}{}", if notes.is_empty() { String::new() } else { format!(":\n• {}", notes.join("\n• ")) });
                                        f.upd_link = Some(url);
                                    }
                                    Ok(None) => { f.upd = crate::tf!("У тебе остання версія ({})", "You have the latest version ({})", crate::changelog::VERSION); f.upd_link = None; }
                                    Err(e) => { f.upd = crate::tf!("Не вдалося перевірити: {e}", "Failed to check: {e}"); f.upd_link = None; }
                                }
                            }
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(crate::tf!("Встановлено: {}", "Installed: {}", crate::changelog::VERSION)).color(FG).font(bold(15.0)));
                            if ui.button(crate::t!("Перевірити оновлення", "Check for updates")).clicked() && f.upd_rx.is_none() {
                                let (tx, rx) = channel();
                                std::thread::spawn(move || { let _ = tx.send(crate::changelog::check()); });
                                f.upd_rx = Some(rx);
                                f.upd = crate::t!("Перевіряю…", "Checking…").into();
                            }
                        });
                        if !f.upd.is_empty() {
                            let c = if f.upd.starts_with(crate::t!("Не", "Failed")) { RED } else if f.upd.starts_with(crate::t!("Є", "New")) { YEL } else if f.upd.starts_with(crate::t!("Пере", "Checking")) { DIM } else { GREEN };
                            ui.label(egui::RichText::new(&f.upd).color(c).size(14.0));
                        }
                        if let Some(u) = &f.upd_link { ui.hyperlink_to(crate::t!("Завантажити нову версію", "Download the new version"), u.clone()); }
                        ui.add_space(8.0);
                        h2(ui, crate::t!("Що змінилося", "What's new"));
                        for (ver, date, items) in crate::changelog::changes() {
                            egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(crate::tf!("Версія {ver}", "Version {ver}")).color(FG).font(bold(15.0)));
                                    ui.label(egui::RichText::new(*date).color(DIM).size(13.0));
                                    if *ver == crate::changelog::VERSION { ui.label(egui::RichText::new(crate::t!("поточна", "current")).color(GREEN).size(12.5)); }
                                });
                                for it in items.iter() { note(ui, &format!("•  {it}")); }
                            });
                        }
                    }
                    _ => {
                        h1(ui, crate::t!("Загальне", "General"));
                        egui::Frame::new().fill(CARD).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(egui::RichText::new(format!("EcoFlow Widget {}", env!("CARGO_PKG_VERSION"))).color(FG).font(bold(16.0)));
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("DinoxTech ·").color(DIM).size(14.0));
                                ui.hyperlink_to("dinoxtech.com", "https://dinoxtech.com/");
                            });
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(crate::t!("Мова", "Language")).color(FG).size(15.0));
                            ui.selectable_value(&mut f.lang, "uk".to_string(), "Українська");
                            ui.selectable_value(&mut f.lang, "en".to_string(), "English");
                        });
                        ui.add_space(6.0);
                        ui.checkbox(&mut f.auto, crate::t!("Запускати разом з Windows", "Start with the system"));
                        ui.add_space(10.0);
                        note(ui, &crate::tf!("Папка віджета: {}", "Widget folder: {}", crate::config::dir().display()));
                        note(ui, crate::t!("Там лежать config.json (твої ключі — не передавай друзям), history.csv та widget.log.", "It contains config.json (your keys — don't share it), history.csv and widget.log."));
                        if ui.button(crate::t!("Відкрити папку", "Open folder")).clicked() { crate::platform::open(&crate::config::dir()); }
                    }
                }
            });
        });
        // ---- buttons
        let any = f.found.iter().any(|d| d.2);
        let ok_r = Rect::from_min_size(pos2(bar_r.max.x - 160.0, bar_r.center().y - 18.0), vec2(140.0, 36.0));
        let cancel_r = Rect::from_min_size(pos2(ok_r.min.x - 130.0, ok_r.min.y), vec2(120.0, 36.0));
        let ok = ui.interact(ok_r, ui.id().with("ok"), Sense::click());
        let keys = !f.ak.trim().is_empty() && !f.sk.trim().is_empty();
        let acct = !f.email.trim().is_empty() && (!f.pw.is_empty() || saved_pw);
        let can = any && (keys || acct);
        ui.painter().rect_filled(ok_r, CornerRadius::same(8), if !can { Color32::from_rgb(50, 70, 58) } else if ok.hovered() { Color32::from_rgb(80, 220, 130) } else { GREEN });
        text(ui, ok_r.center(), Align2::CENTER_CENTER, crate::t!("Зберегти", "Save"), bold(15.0), Color32::BLACK);
        if ok.clicked() && can { save = true; }
        if self.cfg.configured() && button(ui, cancel_r, crate::t!("Скасувати", "Cancel"), "cancel") { cancel = true; }
        if !can {
            text(ui, pos2(bar_r.min.x + 28.0, bar_r.center().y), Align2::LEFT_CENTER, crate::t!("Потрібні ключі або акаунт EcoFlow і хоча б одна станція", "An EcoFlow account or keys and at least one station are required"), font(13.0), DIM);
        }
        if cancel { self.form = None; self.mode = self.base; return; }
        if save {
            let Some(f) = self.form.take() else { return };
            let mut c = self.cfg.clone();
            c.access_key = f.ak.trim().into();
            c.secret_key = f.sk.trim().into();
            c.host = f.host.clone();
            c.devices = f.found.iter().map(|d| Device { sn: d.0.clone(), name: d.1.clone(), hidden: !d.2 }).collect();
            c.app_email = f.email.trim().into();
            c.tray_style = f.style.clone();
            // remember an explicit choice only when it differs from the system language
            c.lang = if f.lang == crate::i18n::system() && c.lang.is_empty() { String::new() } else { f.lang.clone() };
            c.strip = f.strip;
            if !f.pw.is_empty() { c.app_password = dpapi::protect(&f.pw); }
            if c.app_email.is_empty() { c.app_password.clear(); }
            c.save();
            autostart::set(f.auto);
            // only the look changed (tray icon, language, strip): apply in place, no restart
            let same_conn = c.access_key == self.cfg.access_key && c.secret_key == self.cfg.secret_key && c.host == self.cfg.host
                && c.app_email == self.cfg.app_email && f.pw.is_empty()
                && c.devices.iter().map(|d| (&d.sn, d.hidden)).eq(self.cfg.devices.iter().map(|d| (&d.sn, d.hidden)));
            if same_conn && self.cfg.configured() {
                crate::i18n::set(&c.lang);
                self.cfg = c;
                self.base = if self.cfg.strip { Mode::Strip } else { Mode::Hidden };
                self.last_tray.clear();
                self.preview_cache.clear();
                // style F uses a second icon: add or remove it
                let two = self.painter.as_ref().map(|p| p.render(&self.cfg.tray_style, None, Source::Unknown, false).1.is_some()).unwrap_or(false);
                if two && self.tray_src.is_none() {
                    self.tray_src = TrayIconBuilder::new().with_tooltip("EcoFlow").with_menu_on_left_click(false).build().ok();
                } else if !two { self.tray_src = None; }
                self.open_settings();
                if let Some(nf) = self.form.as_mut() { nf.tab = f.tab; }
                return;
            }
            if let Ok(exe) = std::env::current_exe() { let _ = std::process::Command::new(exe).args(["--settings", &f.tab.to_string()]).spawn(); }
            std::process::exit(0);
        }
    }

    /// tray icon previews for the settings page: per style, three sample states
    fn previews(&mut self, ctx: &egui::Context) -> Vec<Vec<(egui::TextureHandle, Option<egui::TextureHandle>)>> {
        if self.preview_cache.is_empty() {
            if let Some(p) = &self.painter {
                let s = 40u32;
                let tex = |name: String, px: Vec<u8>| ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([s as usize, s as usize], &px), egui::TextureOptions::LINEAR);
                for (code, _) in crate::icons::styles() {
                    let mut set = vec![];
                    for (j, (pct, src)) in [(99.0, Source::Grid), (76.0, Source::Sun), (34.0, Source::None)].into_iter().enumerate() {
                        let (a, b) = p.render_px(code, Some(pct), src, true, s);
                        set.push((tex(format!("pv{code}{j}a"), a), b.map(|b| tex(format!("pv{code}{j}b"), b))));
                    }
                    self.preview_cache.push(set);
                }
            }
        }
        self.preview_cache.clone()
    }
}
