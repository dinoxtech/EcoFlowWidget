//! EcoFlow access: official open API (HTTP + MQTT) and the unofficial app API (login + MQTT).
use crate::config::Config;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{json, Map, Value};
use sha2::Sha256;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type Quotas = Map<String, Value>;

fn now_ms() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() }
fn nonce() -> String { format!("{:06}", (now_ms() % 900_000) + 100_000) }

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build().into()
}

fn sign(ak: &str, sk: &str, flat: &[(String, String)]) -> (String, String, String) {
    let mut f = flat.to_vec(); f.sort();
    let n = nonce(); let ts = now_ms().to_string();
    let mut s: Vec<String> = f.iter().map(|(k, v)| format!("{k}={v}")).collect();
    s.push(format!("accessKey={ak}")); s.push(format!("nonce={n}")); s.push(format!("timestamp={ts}"));
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(sk.as_bytes()).unwrap();
    mac.update(s.join("&").as_bytes());
    (n, ts, hex::encode(mac.finalize().into_bytes()))
}

fn check(v: Value) -> Result<Value, String> {
    if v.get("code").map(|c| c.to_string().trim_matches('"').to_string()) == Some("0".into()) {
        Ok(v.get("data").cloned().unwrap_or(Value::Null))
    } else {
        Err(v.get("message").and_then(|m| m.as_str()).unwrap_or(crate::t!("помилка API", "API error")).to_string())
    }
}

pub struct Open { pub ak: String, pub sk: String, pub host: String }

impl Open {
    pub fn from(c: &Config) -> Open { Open { ak: c.access_key.clone(), sk: c.secret_key.clone(), host: c.host() } }

    pub fn get(&self, path: &str, params: &[(String, String)]) -> Result<Value, String> {
        let (n, ts, sg) = sign(&self.ak, &self.sk, params);
        let q: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let url = format!("{}{}{}{}", self.host, path, if q.is_empty() { "" } else { "?" }, q.join("&"));
        let mut r = agent().get(&url).header("accessKey", &self.ak).header("nonce", &n).header("timestamp", &ts).header("sign", &sg)
            .call().map_err(|e| e.to_string())?;
        check(r.body_mut().read_json::<Value>().map_err(|e| e.to_string())?)
    }

    /// Signed PUT with a JSON body (used to change settings). Nested keys are flattened as a.b / a[0] for the signature.
    pub fn put(&self, path: &str, body: &Value) -> Result<Value, String> {
        fn flat(prefix: &str, v: &Value, out: &mut Vec<(String, String)>) {
            match v {
                Value::Object(m) => for (k, x) in m { flat(&if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") }, x, out) },
                Value::Array(a) => for (i, x) in a.iter().enumerate() { flat(&format!("{prefix}[{i}]"), x, out) },
                Value::String(s) => out.push((prefix.into(), s.clone())),
                other => out.push((prefix.into(), other.to_string())),
            }
        }
        let mut fl = vec![];
        flat("", body, &mut fl);
        let (n, ts, sg) = sign(&self.ak, &self.sk, &fl);
        let mut r = agent().put(&format!("{}{}", self.host, path)).header("accessKey", &self.ak).header("nonce", &n)
            .header("timestamp", &ts).header("sign", &sg).header("Content-Type", "application/json;charset=UTF-8")
            .send_json(body).map_err(|e| e.to_string())?;
        check(r.body_mut().read_json::<Value>().map_err(|e| e.to_string())?)
    }

    pub fn devices(&self) -> Result<Vec<Value>, String> {
        Ok(self.get("/iot-open/sign/device/list", &[])?.as_array().cloned().unwrap_or_default())
    }
    pub fn quota_all(&self, sn: &str) -> Result<Quotas, String> {
        Ok(self.get("/iot-open/sign/device/quota/all", &[("sn".into(), sn.into())])?.as_object().cloned().unwrap_or_default())
    }
    pub fn cert(&self) -> Result<Value, String> { self.get("/iot-open/sign/certification", &[]) }
}

/// Try every regional host; returns (host, device list).
pub fn probe(ak: &str, sk: &str) -> Result<(String, Vec<Value>), String> {
    let mut err = String::from(crate::t!("немає відповіді", "no response"));
    for h in ["https://api-e.ecoflow.com", "https://api.ecoflow.com", "https://api-a.ecoflow.com"] {
        let o = Open { ak: ak.into(), sk: sk.into(), host: h.into() };
        match o.devices() { Ok(l) => return Ok((h.into(), l)), Err(e) => err = e }
    }
    Err(err)
}

const APP: &str = "https://api.ecoflow.com";
pub fn app_login(email: &str, password: &str) -> Result<(String, String), String> {
    use base64::Engine;
    let body = json!({"email": email, "password": base64::engine::general_purpose::STANDARD.encode(password),
                      "scene": "IOT_APP", "userType": "ECOFLOW"});
    let mut r = agent().post(&format!("{APP}/auth/login")).header("lang", "en_US").send_json(&body).map_err(|e| e.to_string())?;
    let d = check(r.body_mut().read_json::<Value>().map_err(|e| e.to_string())?)?;
    let token = d["token"].as_str().ok_or(crate::t!("немає токена", "no token"))?.to_string();
    let uid = match &d["user"]["userId"] { Value::String(s) => s.clone(), v => v.to_string() };
    Ok((token, uid))
}
pub fn app_cert(token: &str) -> Result<Value, String> {
    let mut r = agent().get(&format!("{APP}/iot-auth/app/certification")).header("lang", "en_US")
        .header("Authorization", &format!("Bearer {token}")).call().map_err(|e| e.to_string())?;
    check(r.body_mut().read_json::<Value>().map_err(|e| e.to_string())?)
}

/// Stations bound to the EcoFlow account (works for devices the open API refuses).
pub fn app_devices(token: &str) -> Result<Vec<Value>, String> {
    let mut r = agent().get(&format!("{APP}/iot-service/user/device")).header("lang", "en_US")
        .header("Authorization", &format!("Bearer {token}")).call().map_err(|e| e.to_string())?;
    let d = check(r.body_mut().read_json::<Value>().map_err(|e| e.to_string())?)?;
    let mut out = vec![];
    for key in ["bound", "share"] {
        if let Some(m) = d.get(key).and_then(|m| m.as_object()) {
            for (sn, v) in m {
                out.push(json!({"sn": sn, "deviceName": v["deviceName"].as_str().unwrap_or(sn), "online": v["online"].as_i64().unwrap_or(0)}));
            }
        }
    }
    Ok(out)
}

/// Merge an MQTT payload (open or app format) into quotas.
pub fn merge(q: &mut Quotas, p: &Value) {
    if let Some(m) = p.get("data").and_then(|d| d.get("quotaMap")).and_then(|m| m.as_object()) {
        for (k, v) in m { q.insert(k.clone(), v.clone()); }
    }
    if let Some(m) = p.get("params").and_then(|m| m.as_object()) {
        let pre = match p.get("typeCode").and_then(|t| t.as_str()) {
            Some("pdStatus") => "pd", Some("bmsStatus") => "bms_bmsStatus", Some("emsStatus") => "bms_emsStatus",
            Some("invStatus") => "inv", Some("mpptStatus") => "mppt", _ => "",
        };
        for (k, v) in m {
            let key = if k.contains('.') || pre.is_empty() { k.clone() } else { format!("{pre}.{k}") };
            q.insert(key, v.clone());
        }
    }
}
