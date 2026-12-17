//! Station settings: AC / 12V outputs, charge limits, AC charging speed.
//! Two command families exist:
//!  * "TCP" (DELTA Pro, DELTA Max…): params carry a numeric command id (cmdSet 32);
//!  * "module" (RIVER 2, DELTA 2…): moduleType + operateType.
//! Sent via the official open API when developer keys work for the station, otherwise over the app MQTT session.
use crate::api::{Open, Quotas};
use crate::config::Config;
use crate::model::f;
use crate::store::Shared;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug)]
pub enum Cmd { Ac(bool), Car(bool), MaxChg(u32), MinDsg(u32), AcChgW(u32) }

#[derive(Clone, Copy, PartialEq)]
pub enum Family { Tcp, Module }

pub fn family(q: &Quotas) -> Option<Family> {
    if q.contains_key("bmsMaster.soc") || q.contains_key("inv.cfgSlowChgWatts") { Some(Family::Tcp) }
    else if q.contains_key("bms_emsStatus.maxChargeSoc") || q.contains_key("mppt.cfgChgWatts") { Some(Family::Module) }
    else { None }
}

/// Current settings read from the quotas.
pub struct Settings { pub ac: Option<bool>, pub car: Option<bool>, pub max_chg: Option<f64>, pub min_dsg: Option<f64>,
                      pub chg_w: Option<f64>, pub chg_w_range: (f64, f64) }

pub fn settings(q: &Quotas, name: &str) -> Settings {
    let b = |k: &str| f(q, k).map(|v| v != 0.0);
    match family(q) {
        Some(Family::Tcp) => Settings {
            ac: b("inv.cfgAcEnabled"), car: b("mppt.carState"), max_chg: f(q, "ems.maxChargeSoc"), min_dsg: f(q, "ems.minDsgSoc"),
            chg_w: f(q, "inv.cfgSlowChgWatts").filter(|v| *v > 0.0), chg_w_range: (200.0, 2900.0),
        },
        _ => {
            let n = name.to_uppercase();
            let max = if n.contains("MAX") { 660.0 } else if n.contains("PRO") { 940.0 } else if n.contains("DELTA") { 1500.0 } else { 360.0 };
            Settings {
                ac: b("mppt.cfgAcEnabled"), car: b("pd.carState"), max_chg: f(q, "bms_emsStatus.maxChargeSoc"),
                min_dsg: f(q, "bms_emsStatus.minDsgSoc"), chg_w: f(q, "mppt.cfgChgWatts").filter(|v| *v > 0.0), chg_w_range: (50.0, max),
            }
        }
    }
}

fn id() -> u64 { (crate::store::ms() % 900_000_000) as u64 + 100_000_000 }

/// (body for the open API "params" object or full module body, payload for app MQTT)
fn build(fam: Family, sn: &str, q: &Quotas, cmd: Cmd) -> (Value, Value) {
    match fam {
        Family::Tcp => {
            let p = match cmd {
                Cmd::Ac(on) => json!({"id": 66, "enabled": on as u8, "xboost": f(q, "inv.cfgAcXboost").unwrap_or(0.0) as u8}),
                Cmd::Car(on) => json!({"id": 81, "enabled": on as u8}),
                Cmd::MaxChg(v) => json!({"id": 49, "maxChgSoc": v}),
                Cmd::MinDsg(v) => json!({"id": 51, "minDsgSoc": v}),
                Cmd::AcChgW(w) => json!({"id": 69, "slowChgPower": w}),
            };
            let mut open = p.clone();
            open["cmdSet"] = json!(32);
            (json!({"sn": sn, "params": open}),
             json!({"from": "Android", "id": id().to_string(), "moduleType": 0, "operateType": "TCP", "params": p, "version": "1.0"}))
        }
        Family::Module => {
            let (m, op, p) = match cmd {
                Cmd::Ac(on) => (5, "acOutCfg", json!({"enabled": on as u8, "xboost": f(q, "mppt.cfgAcXboost").unwrap_or(255.0) as u32,
                                                     "out_voltage": 4294967295u32, "out_freq": 255})),
                Cmd::Car(on) => (5, "mpptCar", json!({"enabled": on as u8})),
                Cmd::MaxChg(v) => (2, "upsConfig", json!({"maxChgSoc": v})),
                Cmd::MinDsg(v) => (2, "dsgCfg", json!({"minDsgSoc": v})),
                Cmd::AcChgW(w) => (5, "acChgCfg", json!({"chgWatts": w, "chgPauseFlag": 0})),
            };
            (json!({"id": id(), "version": "1.0", "sn": sn, "moduleType": m, "operateType": op, "params": p.clone()}),
             json!({"from": "Android", "id": id().to_string(), "moduleType": m, "operateType": op, "params": p, "version": "1.0"}))
        }
    }
}

/// Send a command; blocking (call from a thread). Ok(text) describes how it went.
pub fn send(cfg: &Config, st: &Shared, sn: &str, cmd: Cmd) -> Result<String, String> {
    let (q, open_ok) = {
        let g = st.lock().unwrap();
        let s = g.stations.iter().find(|s| s.sn == sn).ok_or(crate::t!("станцію не знайдено", "station not found"))?;
        (s.q.clone(), s.via_open)
    };
    let fam = family(&q).ok_or(crate::t!("ця модель поки не підтримує керування", "this model does not support control yet"))?;
    let (open_body, app_payload) = build(fam, sn, &q, cmd);
    crate::log(&format!("cmd {sn} {cmd:?} open={open_ok}"));
    if open_ok && cfg.has_keys() {
        match Open::from(cfg).put("/iot-open/sign/device/quota", &open_body) {
            Ok(_) => return Ok(crate::t!("надіслано", "sent").into()),
            Err(e) => crate::log(&format!("open set failed: {e}")),
        }
    }
    let (client, uid) = {
        let g = st.lock().unwrap();
        (g.app_client.clone(), g.app_uid.clone())
    };
    let client = client.ok_or(crate::t!("потрібен вхід в акаунт EcoFlow (Налаштування → Підключення)", "EcoFlow account sign-in required (Settings → Connection)"))?;
    client.publish(format!("/app/{uid}/{sn}/thing/property/set"), rumqttc::QoS::AtLeastOnce, false, app_payload.to_string())
        .map_err(|e| e.to_string())?;
    Ok(crate::t!("надіслано", "sent").into())
}
