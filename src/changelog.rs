//! Version history shown in Settings → «Оновлення», and the update check.

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Updates come from the latest GitHub release of this repository (tag like v1.2.0).
pub const REPO: &str = "dinoxtech/EcoFlowWidget";

pub const CHANGES: &[(&str, &str, &[&str])] = &[
    ("1.1.1", "18.12.2026", &[
        "Кнопка «Історія» в огляді, деталях і компактній панелі",
        "Картки станцій в огляді розтягуються на всю ширину",
        "Значок у треї, мова і смужка застосовуються одразу, без перезапуску віджета",
        "Після збереження налаштування лишаються відкритими на тій самій вкладці",
    ]),
    ("1.1.0", "18.12.2026", &[
        "Керування станцією: розетки AC і 12V, межі заряду й розряду, швидкість заряду від мережі",
        "«Сьогодні»: скільки енергії взято з мережі, від сонця і віддано за день",
        "Можна працювати лише з акаунтом EcoFlow, без ключів розробника — станції підтягуються самі",
        "Версія для macOS (значки в рядку меню, пароль у Keychain)",
        "Вікно «світла немає»: тривалість відключення з історії, поради лише про менше навантаження",
        "Коли світла немає, одразу пише, на скільки вистачить заряду",
        "Заряд кожної дод. батареї в компактній панелі",
        "Тип батареї (LiFePO4 / NMC) визначається за напругою комірок, а не за назвою",
        "Працює буфер обміну (Ctrl+V / ⌘V) у полях налаштувань",
        "Налаштування більше не висять поверх усіх вікон",
        "Файл dump.json з усіма даними станції — для діагностики нових моделей",
        "Вкладка «Оновлення» з історією змін",
    ]),
    ("1.0.0", "17.12.2026", &[
        "Перший випуск на Rust: один exe-файл без встановлення",
        "Значки в треї: 7 варіантів на вибір, налаштування з вкладками",
        "Компактна панель, огляд з кільцями, деталі станції з потоками енергії, смужка над панеллю задач",
        "Вікно «світла немає» з часом роботи на поточному навантаженні",
        "Таблиця батарей: заряд, цикли, стан, температура, потік; пояснення помилок; попередження про холод",
        "Історія заряду й навантаження з графіками",
        "Автозапуск з Windows, віджет запам'ятовує, куди його перетягли",
    ]),
];

pub const CHANGES_EN: &[(&str, &str, &[&str])] = &[
    ("1.1.1", "2026-12-18", &[
        "“History” button in the overview, details and compact panel",
        "Station cards in the overview stretch to the full width",
        "Tray icon, language and strip apply instantly, without restarting the widget",
        "After saving, settings stay open on the same tab",
    ]),
    ("1.1.0", "2026-12-18", &[
        "Station control: AC and 12V outputs, charge and discharge limits, AC charging speed",
        "“Today”: energy taken from the grid, from solar and delivered during the day",
        "Works with just an EcoFlow account, no developer keys needed — stations are found automatically",
        "macOS version (icons in the menu bar, password in Keychain)",
        "“Power outage” window: outage duration from history, tips only for lower loads",
        "During an outage it says right away how long the charge will last",
        "Charge of every extra battery in the compact panel",
        "Battery type (LiFePO4 / NMC) is detected from cell voltage, not from the name",
        "Clipboard works (Ctrl+V / ⌘V) in settings fields",
        "Settings no longer stay on top of all windows",
        "dump.json file with all station data — for diagnosing new models",
        "“Updates” tab with the change history",
    ]),
    ("1.0.0", "2026-12-17", &[
        "First Rust release: a single exe, no installation",
        "Tray icons: 7 styles to choose from, settings with tabs",
        "Compact panel, ring overview, station details with energy flow, strip above the taskbar",
        "“Power outage” window with runtime at the current load",
        "Battery table: charge, cycles, health, temperature, flow; error explanations; cold warning",
        "Charge and load history with charts",
        "Start with Windows; the widget remembers where you dragged it",
    ]),
];

pub fn changes() -> &'static [(&'static str, &'static str, &'static [&'static str])] {
    if crate::i18n::en() { CHANGES_EN } else { CHANGES }
}

/// Ok(Some((version, url, notes))) when a newer version is available, Ok(None) when up to date.
pub fn check() -> Result<Option<(String, String, Vec<String>)>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(10)))
        .http_status_as_error(false).build().into();
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut r = agent.get(&url).header("User-Agent", "EcoFlowWidget").header("Accept", "application/vnd.github+json")
        .call().map_err(|e| e.to_string())?;
    if r.status() == 404 { return Ok(None); } // no releases yet
    if r.status() != 200 { return Err(crate::tf!("сервер оновлень відповів {}", "update server replied {}", r.status())); }
    let v: serde_json::Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
    let latest = v["tag_name"].as_str().ok_or(crate::t!("немає поля version", "no version field"))?.trim_start_matches('v').to_string();
    if newer(&latest, VERSION) {
        let notes = v["body"].as_str().unwrap_or("").lines().map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim().to_string())
            .filter(|l| !l.is_empty() && !l.starts_with('#')).take(12).collect();
        let link = v["html_url"].as_str().map(String::from).unwrap_or(format!("https://github.com/{REPO}/releases/latest"));
        Ok(Some((latest, link, notes)))
    } else { Ok(None) }
}

fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| s.split('.').map(|x| x.trim().parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}
