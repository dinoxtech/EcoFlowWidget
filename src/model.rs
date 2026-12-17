//! Derived readings from raw quota maps (works for DELTA Pro and RIVER 2 keys).
use crate::api::Quotas;
use crate::store::Station;

pub fn f(q: &Quotas, k: &str) -> Option<f64> { q.get(k).and_then(|v| v.as_f64()) }
pub fn first(q: &Quotas, ks: &[&str]) -> Option<f64> { ks.iter().find_map(|k| f(q, k)) }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source { Grid, Sun, Both, None, Unknown }

pub struct Battery { pub name: &'static str, pub soc: Option<f64>, pub cycles: Option<f64>, pub soh: Option<f64>,
                     pub temp: Option<f64>, pub min_temp: Option<f64>, pub watts: f64, pub err: i64, pub all_err: i64,
                     pub cell_spread: Option<f64>, pub full: Option<f64>, pub design: Option<f64> }

pub struct View {
    pub soc: f64, pub win: f64, pub wout: f64, pub ac_in_v: Option<f64>, pub ac_in_hz: Option<f64>,
    pub out_v: Option<f64>, pub out_hz: Option<f64>, pub out_a: Option<f64>, pub sun: f64,
    pub grid: Option<bool>, pub source: Source, pub wh: f64, pub left_min: Option<f64>, pub chg_min: Option<f64>,
    pub batteries: Vec<Battery>, pub ports: Vec<(&'static str, Option<bool>, f64)>, pub chem: &'static str,
}

fn bms() -> [(&'static str, &'static str); 4] { [("bmsMaster", crate::t!("станція", "station")), ("bmsSlave1", crate::t!("дод. бат. 1", "extra bat. 1")), ("bmsSlave2", crate::t!("дод. бат. 2", "extra bat. 2")), ("bms_bmsStatus", crate::t!("батарея", "battery"))] }

pub fn chem(name: &str) -> &'static str {
    let n = name.to_uppercase();
    if ["RIVER 2", "RIVER 3", "DELTA 2", "DELTA 3", "DELTA PRO", "TRAIL", "GLACIER", "WAVE"].iter().any(|k| n.contains(k)) { "LiFePO4" }
    else if ["RIVER MAX", "RIVER PRO", "RIVER MINI", "DELTA MAX", "DELTA MINI"].iter().any(|k| n.contains(k)) || n == "RIVER" || n == "DELTA" { "Li-ion NMC" }
    else { "" }
}

/// Chemistry from cell voltage when the station reports it (LiFePO4 cells stay ≤ ~3.5 V, NMC sits well above),
/// otherwise from the model name (users rename stations, so the name is only a fallback).
fn chem_of(q: &Quotas, name: &str) -> &'static str {
    let mut cells: Vec<f64> = vec![];
    for (b, _) in bms() {
        for k in ["maxCellVol", "minCellVol"] {
            if let Some(v) = f(q, &format!("{b}.{k}")) { cells.push(if v > 100.0 { v / 1000.0 } else { v }); }
        }
        if let Some(a) = q.get(&format!("{b}.cellVol")).and_then(|v| v.as_array()) {
            cells.extend(a.iter().filter_map(|x| x.as_f64()).map(|v| if v > 100.0 { v / 1000.0 } else { v }));
        }
    }
    let cells: Vec<f64> = cells.into_iter().filter(|v| *v > 2.0 && *v < 4.5).collect();
    if !cells.is_empty() {
        let max = cells.iter().cloned().fold(0.0, f64::max);
        return if max < 3.52 { "LiFePO4" } else { "Li-ion NMC" };
    }
    chem(name)
}

pub fn view(s: &Station) -> View {
    let q = &s.q;
    let soc = first(q, &["ems.f32LcdShowSoc", "ems.lcdShowSoc", "pd.soc", "bms_bmsStatus.soc"]).unwrap_or(0.0);
    let win = f(q, "pd.wattsInSum").unwrap_or(f(q, "inv.inputWatts").unwrap_or(0.0) + f(q, "mppt.inWatts").unwrap_or(0.0));
    let wout = f(q, "pd.wattsOutSum").unwrap_or(0.0);
    let ac_in_v = f(q, "inv.acInVol").map(|v| v / 1000.0);
    let grid = ac_in_v.map(|v| v > 100.0).or(if f(q, "inv.inputWatts").unwrap_or(0.0) > 0.0 { Some(true) } else { None });
    let sun = f(q, "mppt.inWatts").unwrap_or(0.0);
    let source = match (grid, sun > 5.0) {
        (Some(true), true) => Source::Both, (Some(true), false) => Source::Grid, (_, true) => Source::Sun,
        (Some(false), false) => Source::None, (None, false) => Source::Unknown,
    };
    let mut batteries = vec![]; let mut wh = 0.0;
    for (b, name) in bms() {
        let g = |k: &str| f(q, &format!("{b}.{k}"));
        if g("soc").is_none() && g("cycles").is_none() { continue; }
        let mut vol = g("vol").unwrap_or(0.0); if vol < 1000.0 { vol *= 1000.0 } // RIVER reports volts
        wh += g("remainCap").unwrap_or(0.0) * vol / 1e6;
        let cells: Vec<f64> = q.get(&format!("{b}.cellVol")).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
        let spread = if cells.is_empty() { None } else { Some(cells.iter().cloned().fold(f64::MIN, f64::max) - cells.iter().cloned().fold(f64::MAX, f64::min)) };
        batteries.push(Battery { name, soc: g("soc"), cycles: g("cycles"), soh: g("soh"), temp: g("maxCellTemp").or(g("temp")),
            min_temp: g("minCellTemp"), watts: g("amp").unwrap_or(0.0) * vol / 1e6, err: g("errCode").unwrap_or(0.0) as i64,
            all_err: g("allErrCode").unwrap_or(0.0) as i64, cell_spread: spread, full: g("fullCap"), design: g("designCap") });
    }
    let left_min = if wout > 5.0 && wh > 0.0 { Some(wh * 0.9 / wout * 60.0) } else { None };
    let chg_min = first(q, &["ems.chgRemainTime", "bms_emsStatus.chgRemainTime"]).filter(|m| *m > 0.0 && *m < 60.0 * 72.0);
    let river = q.contains_key("bms_bmsStatus.soc") || q.contains_key("bms_emsStatus.dsgRemainTime");
    let on = |k: &str| f(q, k).map(|v| v != 0.0);
    let usbw: f64 = ["pd.usb1Watts", "pd.usb2Watts", "pd.qcUsb1Watts", "pd.qcUsb2Watts", "pd.typec1Watts", "pd.typec2Watts"].iter().filter_map(|k| f(q, k)).sum();
    let carw = f(q, "pd.carWatts").filter(|v| *v > 0.0).or(f(q, "mppt.carOutWatts")).unwrap_or(0.0);
    let mut ports = vec![("AC", on(if river { "mppt.cfgAcEnabled" } else { "inv.cfgAcEnabled" }), f(q, "inv.outputWatts").unwrap_or(0.0))];
    if !river { ports.push(("USB", on("pd.dcOutState"), usbw)); }
    ports.push(("12V", on(if river { "pd.carState" } else { "mppt.carState" }), carw));
    View { soc, win, wout, ac_in_v, ac_in_hz: f(q, "inv.acInFreq"), out_v: f(q, "inv.invOutVol").map(|v| v / 1000.0),
        out_hz: f(q, "inv.invOutFreq"), out_a: f(q, "inv.invOutAmp").map(|v| v / 1000.0), sun, grid, source, wh, left_min, chg_min,
        batteries, ports, chem: chem_of(q, &s.name) }
}

pub fn fmt_min(m: Option<f64>) -> String {
    match m { Some(m) if m > 0.0 && m < 60.0 * 200.0 => { let (h, mm) = ((m / 60.0) as i64, (m % 60.0) as i64); if h > 0 { crate::tf!("{h} год {mm:02} хв", "{h} h {mm:02} min") } else { crate::tf!("{mm} хв", "{mm} min") } } _ => "—".into() }
}
