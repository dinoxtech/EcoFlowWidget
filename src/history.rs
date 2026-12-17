use crate::store::Shared;
use std::io::Write;

const TPL: &str = include_str!("history_tpl.html");

pub fn log(st: &Shared) {
    let path = crate::config::dir().join("history.csv");
    let new = !path.exists();
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    if new { let _ = writeln!(f, "ts,sn,soc,win,wout,grid,sun,b1,b2,b3"); }
    let ts = crate::store::ms() / 1000;
    for s in st.lock().unwrap().stations.iter().filter(|s| s.online && !s.q.is_empty()) {
        let v = crate::model::view(s);
        let g = v.grid.map(|g| (g as i32).to_string()).unwrap_or_default();
        let _ = writeln!(f, "{ts},{},{:.1},{},{},{g},{},,,", s.sn, v.soc, v.win, v.wout, v.sun);
    }
}

/// Unix time of the last history row where this station still had mains power.
pub fn last_grid_on(sn: &str) -> Option<u64> {
    let txt = std::fs::read_to_string(crate::config::dir().join("history.csv")).ok()?;
    txt.lines().rev().filter_map(|l| {
        let c: Vec<&str> = l.split(',').collect();
        (c.len() > 5 && c[1] == sn && c[5] == "1").then(|| c[0].parse::<u64>().ok()).flatten()
    }).next()
}

pub fn open(st: &Shared) {
    let path = crate::config::dir().join("history.csv");
    let names: serde_json::Map<String, serde_json::Value> = st.lock().unwrap().stations.iter().map(|s| (s.sn.clone(), s.name.clone().into())).collect();
    let mut data: serde_json::Map<String, serde_json::Value> = Default::default();
    if let Ok(txt) = std::fs::read_to_string(&path) {
        for line in txt.lines().skip(1) {
            let c: Vec<&str> = line.split(',').collect();
            if c.len() < 7 { continue; }
            let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.0);
            let grid = if c[5].is_empty() { serde_json::Value::Null } else { n(5).into() };
            let row = serde_json::json!([n(0), n(2), n(3), n(4), grid, n(6)]);
            data.entry(c[1].to_string()).or_insert_with(|| serde_json::Value::Array(vec![])).as_array_mut().unwrap().push(row);
        }
    }
    let mut tpl = TPL.to_string();
    if crate::i18n::en() {
        for (u, e) in [("lang=\"uk\"", "lang=\"en\""), ("EcoFlow — історія", "EcoFlow — history"), ("Історія EcoFlow", "EcoFlow history"),
            ("Записує віджет раз на хвилину, поки він запущений.", "The widget records once a minute while it is running."),
            ("Ще замало даних за цей період. Віджет записує точку раз на хвилину.", "Not enough data for this period yet. The widget records a point once a minute."),
            ("заряд, мін–макс", "charge, min–max"), ("віддано навантаженню", "delivered to load"), ("світла не було", "power outage"),
            ("без мережі", "without grid"), ("від сонця", "from solar"), ("увійшло", "charged in"), ("Заряд, %", "Charge, %"),
            ("Потужність, ", "Power, "), (">заряд<", ">charge<"), (">вхід<", ">input<"), (">вихід<", ">output<"), (">сонце<", ">solar<"),
            ("кВт·год", "kWh"), ("\"6 год\"", "\"6 h\""), ("\"24 год\"", "\"24 h\""), ("\"7 днів\"", "\"7 days\""),
            ("\"30 днів\"", "\"30 days\""), ("\"усе\"", "\"all\""), ("год ${m} хв", "h ${m} min"), ("${m} хв", "${m} min")] {
            tpl = tpl.replace(u, e);
        }
    }
    let html = tpl.replace("/*DATA*/null", &serde_json::json!({"names": names, "data": data}).to_string());
    let out = crate::config::dir().join("history.html");
    if std::fs::write(&out, html).is_ok() { crate::platform::open(&out); }
}

// ---------- energy for today ----------
use std::sync::{Mutex, OnceLock};

/// Cumulative Wh counters some stations keep: mains in, solar in, AC out.
const CNT: [&str; 3] = ["pd.chgPowerAc", "pd.chgSunPower", "pd.dsgPowerAc"];

fn today() -> String { chrono::Local::now().format("%Y-%m-%d").to_string() }
fn day_start() -> u64 {
    use chrono::TimeZone;
    let d = chrono::Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap();
    chrono::Local.from_local_datetime(&d).earliest().map(|t| t.timestamp() as u64).unwrap_or(0)
}

fn base() -> &'static Mutex<serde_json::Value> {
    static B: OnceLock<Mutex<serde_json::Value>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(std::fs::read_to_string(crate::config::dir().join("energy.json")).ok()
        .and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::json!({}))))
}

/// Called every minute: keeps the counter values at the start of each day.
pub fn track_counters(st: &Shared) {
    let day = today();
    let mut b = base().lock().unwrap();
    for s in st.lock().unwrap().stations.iter() {
        let cur: Vec<f64> = CNT.iter().filter_map(|k| crate::model::f(&s.q, k)).collect();
        if cur.len() < CNT.len() { continue; }
        let e = &mut b[&s.sn];
        if e["date"].as_str() != Some(&day) {
            // yesterday's last reading is the best start for today (covers the time the PC was off overnight)
            let start = if e["last"].is_array() { e["last"].clone() } else { serde_json::json!(cur) };
            *e = serde_json::json!({"date": day, "base": start});
        }
        e["last"] = serde_json::json!(cur);
    }
    let _ = std::fs::write(crate::config::dir().join("energy.json"), b.to_string());
}

fn integrated() -> std::collections::HashMap<String, [f64; 3]> {
    static C: OnceLock<Mutex<(Option<std::time::Instant>, std::collections::HashMap<String, [f64; 3]>)>> = OnceLock::new();
    let c = C.get_or_init(|| Mutex::new((None, Default::default())));
    let mut g = c.lock().unwrap();
    if g.0.map(|t| t.elapsed().as_secs() < 60).unwrap_or(false) { return g.1.clone(); }
    let start = day_start();
    let mut m: std::collections::HashMap<String, [f64; 3]> = Default::default();
    if let Ok(txt) = std::fs::read_to_string(crate::config::dir().join("history.csv")) {
        for l in txt.lines().skip(1) {
            let c: Vec<&str> = l.split(',').collect();
            if c.len() < 7 || c[0].parse::<u64>().unwrap_or(0) < start { continue; }
            let n = |i: usize| c[i].parse::<f64>().unwrap_or(0.0);
            let e = m.entry(c[1].to_string()).or_default();
            // one row per minute: W / 60 = Wh
            let sun = n(6);
            e[0] += (n(3) - sun).max(0.0) / 60.0; e[1] += sun / 60.0; e[2] += n(4) / 60.0;
        }
    }
    *g = (Some(std::time::Instant::now()), m.clone());
    m
}

/// Today's energy in Wh: (from mains, from sun, given out). Exact counters when the station has them,
/// otherwise summed from the widget's own minute log (only while the widget was running).
pub fn energy_today(sn: &str, q: &crate::api::Quotas) -> Option<([f64; 3], bool)> {
    let cur: Vec<f64> = CNT.iter().filter_map(|k| crate::model::f(q, k)).collect();
    if cur.len() == CNT.len() {
        let b = base().lock().unwrap();
        if let Some(st) = b[sn]["base"].as_array() {
            if b[sn]["date"].as_str() == Some(&today()) {
                let s: Vec<f64> = st.iter().filter_map(|x| x.as_f64()).collect();
                if s.len() == 3 { return Some(([cur[0] - s[0], cur[1] - s[1], cur[2] - s[2]].map(|x| x.max(0.0)), true)); }
            }
        }
    }
    integrated().get(sn).map(|e| (*e, false))
}
