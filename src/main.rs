#![windows_subsystem = "windows"]
#[macro_use] mod i18n;
mod api; mod changelog; mod control; mod platform; mod config; mod history; mod icons; mod model; mod store; mod ui;

pub fn log(m: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config::dir().join("widget.log")) {
        let _ = writeln!(f, "{:?} {m}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    }
}

fn main() {
    std::panic::set_hook(Box::new(|i| log(&format!("PANIC: {i}"))));
    log("main");
    i18n::set(&config::Config::load().lang);
    // diagnostics: re-send each station's current "charge up to" value (a no-op) and log what happened
    if std::env::args().any(|a| a == "--selftest-set") {
        let cfg = config::Config::load();
        let st = store::start(&cfg, std::sync::Arc::new(|| {}));
        std::thread::sleep(std::time::Duration::from_secs(30));
        let list: Vec<(String, Option<f64>)> = st.lock().unwrap().stations.iter()
            .map(|s| (s.sn.clone(), control::settings(&s.q, &s.name).max_chg)).collect();
        for (sn, cur) in list {
            if let Some(v) = cur { log(&format!("selftest {sn} max_chg={v}: {:?}", control::send(&cfg, &st, &sn, control::Cmd::MaxChg(v as u32)))); }
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
        return;
    }
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("EcoFlow")
            .with_decorations(false).with_transparent(cfg!(target_os = "macos")).with_always_on_top()
            .with_taskbar(false).with_resizable(false).with_visible(true).with_position([-32000.0, -32000.0])
            .with_inner_size([1.0, 1.0]),
        ..Default::default()
    };
    let r = eframe::run_native("EcoFlow", opts, Box::new(|cc| Ok(Box::new(ui::App::new(cc)))));
    if let Err(e) = r { log(&format!("eframe error: {e}")); }
}
