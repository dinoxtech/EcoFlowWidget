//! Shared station state and background workers.
use crate::api::{self, merge, Open, Quotas};
use crate::config::Config;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Station {
    pub sn: String, pub name: String, pub q: Quotas,
    pub online: bool, pub error: Option<String>, pub updated: Option<Instant>,
    /// the open API serves this station (so commands can go through it)
    pub via_open: bool,
}

#[derive(Default)]
pub struct State { pub stations: Vec<Station>, pub app_error: Option<String>,
    pub app_client: Option<rumqttc::Client>, pub app_uid: String }

pub type Shared = Arc<Mutex<State>>;
pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub fn start(cfg: &Config, wake: Wake) -> Shared {
    let st: Shared = Arc::new(Mutex::new(State {
        stations: cfg.devices.iter().map(|d| Station { sn: d.sn.clone(), name: d.name.clone(), online: true, ..Default::default() }).collect(),
        ..Default::default()
    }));
    if cfg.has_keys() {
        { let (st, c, w) = (st.clone(), cfg.clone(), wake.clone()); std::thread::spawn(move || poller(st, c, w)); }
        { let (st, c, w) = (st.clone(), cfg.clone(), wake.clone()); std::thread::spawn(move || open_mqtt(st, c, w)); }
    }
    if let Some(pw) = cfg.password() {
        if !cfg.app_email.is_empty() { let (st, c, w) = (st.clone(), cfg.clone(), wake.clone()); std::thread::spawn(move || app_mqtt(st, c, pw, w)); }
    }
    { let st = st.clone(); std::thread::spawn(move || loop { std::thread::sleep(Duration::from_secs(60)); crate::history::log(&st); crate::history::track_counters(&st); dump(&st); }); }
    { let st = st.clone(); std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(20)); crate::history::track_counters(&st); }); }
    st
}

fn update(st: &Shared, sn: &str, f: impl FnOnce(&mut Station)) {
    if let Some(s) = st.lock().unwrap().stations.iter_mut().find(|s| s.sn == sn) { f(s) }
}

fn poller(st: Shared, cfg: Config, wake: Wake) {
    let open = Open::from(&cfg);
    loop {
        if let Ok(list) = open.devices() {
            for d in list {
                let sn = d["sn"].as_str().unwrap_or_default().to_string();
                update(&st, &sn, |s| s.online = d["online"].as_i64() == Some(1));
            }
        }
        for sn in cfg.devices.iter().map(|d| d.sn.clone()) {
            match open.quota_all(&sn) {
                Ok(q) => update(&st, &sn, |s| { for (k, v) in q { s.q.insert(k, v); } s.error = None; s.via_open = true; s.updated = Some(Instant::now()); }),
                Err(e) => update(&st, &sn, |s| if s.q.is_empty() || s.error.is_some() { s.error = Some(e) }),
            }
        }
        wake();
        std::thread::sleep(Duration::from_secs(15));
    }
}

fn mqtt_loop(host: &str, port: u16, id: String, user: &str, pass: &str, subs: Vec<String>,
             on_connect: impl Fn(&rumqttc::Client), mut on_msg: impl FnMut(&str, &[u8])) -> Result<(), String> {
    use rumqttc::{Client, Event, MqttOptions, Packet, QoS, Transport};
    let mut o = MqttOptions::new(id, host, port);
    o.set_credentials(user, pass); o.set_keep_alive(Duration::from_secs(30));
    o.set_transport(Transport::tls_with_default_config());
    let (client, mut conn) = Client::new(o, 50);
    for ev in conn.iter() {
        match ev {
            Ok(Event::Incoming(Packet::ConnAck(_))) => {
                for t in &subs { let _ = client.subscribe(t.clone(), QoS::AtMostOnce); }
                on_connect(&client);
            }
            Ok(Event::Incoming(Packet::Publish(p))) => on_msg(&p.topic, &p.payload),
            Err(e) => return Err(e.to_string()),
            _ => {}
        }
    }
    Ok(())
}

fn open_mqtt(st: Shared, cfg: Config, wake: Wake) {
    let open = Open::from(&cfg);
    loop {
        if let Ok(c) = open.cert() {
            let acct = c["certificateAccount"].as_str().unwrap_or_default().to_string();
            let subs = cfg.devices.iter().map(|d| format!("/open/{acct}/{}/quota", d.sn)).collect();
            let port = c["port"].as_str().and_then(|p| p.parse().ok()).unwrap_or(8883);
            let _ = mqtt_loop(c["url"].as_str().unwrap_or("mqtt-e.ecoflow.com"), port, format!("open_{}", uuid::Uuid::new_v4().simple()),
                &acct, c["certificatePassword"].as_str().unwrap_or_default(), subs, |_| {}, |topic, payload| {
                    if let Ok(v) = serde_json::from_slice::<Value>(payload) {
                        if let Some(sn) = cfg.devices.iter().find(|d| topic.contains(&d.sn)).map(|d| d.sn.clone()) {
                            update(&st, &sn, |s| { merge(&mut s.q, &v); s.updated = Some(Instant::now()); });
                            wake();
                        }
                    }
                });
        }
        std::thread::sleep(Duration::from_secs(30));
    }
}

fn app_mqtt(st: Shared, cfg: Config, pw: String, wake: Wake) {
    loop {
        let res = (|| -> Result<(), String> {
            let (token, uid) = api::app_login(&cfg.app_email, &pw)?;
            let c = api::app_cert(&token)?;
            // online flags from the account (the only source when there are no developer keys)
            {
                let (st, w, token) = (st.clone(), wake.clone(), token.clone());
                std::thread::spawn(move || loop {
                    match api::app_devices(&token) {
                        Ok(list) => for d in list {
                            let sn = d["sn"].as_str().unwrap_or_default().to_string();
                            update(&st, &sn, |s| s.online = d["online"].as_i64() == Some(1));
                        },
                        Err(_) => return,
                    }
                    w();
                    std::thread::sleep(Duration::from_secs(60));
                });
            }
            let sns: Vec<String> = cfg.devices.iter().map(|d| d.sn.clone()).collect();
            let mut subs = vec![];
            for sn in &sns { subs.push(format!("/app/device/property/{sn}")); subs.push(format!("/app/{uid}/{sn}/thing/property/get_reply")); subs.push(format!("/app/{uid}/{sn}/thing/property/set_reply")); }
            st.lock().unwrap().app_error = None;
            let port = c["port"].as_str().and_then(|p| p.parse().ok()).unwrap_or(8883);
            let (sns2, uid2, st2) = (sns.clone(), uid.clone(), st.clone());
            mqtt_loop(c["url"].as_str().unwrap_or("mqtt-e.ecoflow.com"), port, format!("ANDROID_{}_{uid}", uuid::Uuid::new_v4()),
                c["certificateAccount"].as_str().unwrap_or_default(), c["certificatePassword"].as_str().unwrap_or_default(), subs,
                move |client| {
                    { let mut g = st2.lock().unwrap(); g.app_client = Some(client.clone()); g.app_uid = uid2.clone(); }
                    // ask every station for its full state now and every 30 s
                    let (client, sns, uid) = (client.clone(), sns2.clone(), uid2.clone());
                    std::thread::spawn(move || loop {
                        for sn in &sns {
                            let msg = json!({"from":"Android","id": (super::store::ms() % 999_999_999).to_string(),"moduleType":0,
                                             "operateType":"latestQuotas","params":{},"version":"1.0"});
                            if client.publish(format!("/app/{uid}/{sn}/thing/property/get"), rumqttc::QoS::AtMostOnce, false, msg.to_string()).is_err() { return; }
                        }
                        std::thread::sleep(Duration::from_secs(30));
                    });
                },
                |topic, payload| {
                    if topic.ends_with("set_reply") { crate::log(&format!("set_reply {topic}: {}", String::from_utf8_lossy(payload).chars().take(300).collect::<String>())); return; }
                    if let Ok(v) = serde_json::from_slice::<Value>(payload) {
                        if let Some(sn) = sns.iter().find(|sn| topic.contains(sn.as_str())) {
                            update(&st, sn, |s| { merge(&mut s.q, &v); s.updated = Some(Instant::now()); s.error = None; });
                            wake();
                        }
                    }
                })
        })();
        if let Err(e) = res { st.lock().unwrap().app_error = Some(e); wake(); }
        std::thread::sleep(Duration::from_secs(60));
    }
}

pub fn ms() -> u128 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() }

/// All raw fields of every station -> dump.json (for diagnosing new models).
fn dump(st: &Shared) {
    let g = st.lock().unwrap();
    let mut m = serde_json::Map::new();
    for s in &g.stations {
        let mut keys: Vec<_> = s.q.iter().collect();
        keys.sort_by(|a, b| a.0.cmp(b.0));
        let o: serde_json::Map<String, Value> = keys.into_iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        m.insert(format!("{} ({})", s.name, s.sn), Value::Object(o));
    }
    let _ = std::fs::write(crate::config::dir().join("dump.json"), serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default());
}
