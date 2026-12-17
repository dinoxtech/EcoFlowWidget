# EcoFlow Widget

Battery charge of your EcoFlow power stations right in the Windows tray / macOS menu bar.
A single small executable, no installation. Ukrainian and English UI.

By **DinoxTech** · https://dinoxtech.com/

## Features

- Tray icon with the main station's charge and power source (grid ⚡ / solar ☀ / outage — grey crossed ⚡), 7 icon styles
- Compact panel, overview with a ring per station, station details with energy flow
- How long the charge will last at the current load; automatic “power outage” window
- Battery table: charge, cycles, health, temperature, flow; extra batteries; error explanations; cold warning
- Station control: AC and 12V outputs, charge / discharge limits, AC charging speed
- Energy today: from grid, from solar, delivered
- Charge and load history with charts
- Optional strip with all stations above the taskbar
- Start with the system, remembers window positions
- Update check via GitHub Releases

## Getting started

1. Download the latest release from [Releases](https://github.com/dinoxtech/EcoFlowWidget/releases) and unzip it anywhere.
2. Run `EcoFlow Widget.exe` (Windows) or `EcoFlow Widget.app` (macOS).
   Windows SmartScreen may warn about an unsigned app: “More info” → “Run anyway”.
   On macOS: right-click the app → Open.
3. Settings → **Connection**: enter the email and password of your EcoFlow app and press “Check sign-in” —
   your stations are found automatically. Alternatively use EcoFlow developer keys
   (https://developer-eu.ecoflow.com/ → Become a Developer → Security → Create).
4. On the **Stations** tab choose which stations to show and their order → Save.

Left click on the tray icon opens the compact panel, right click opens the menu.

Your settings are stored in `config.json` next to the exe (macOS: `~/Library/Application Support/EcoFlow Widget`).
**Never share this file** — it contains your keys. The account password is stored encrypted
(Windows DPAPI / macOS Keychain) and works only for your user on your computer.

## Supported stations

Tested with DELTA Pro, RIVER 2 Max and RIVER 2 Pro. Other DELTA / RIVER models usually work for monitoring;
control is available for the DELTA Pro / DELTA Max family and the RIVER 2 / DELTA 2 family.

## Building

Requires Rust (stable).

```
cargo build --release
```

macOS (on a Mac): `./build-mac.sh` builds a universal `EcoFlow Widget.app` and a zip in `dist/`.

## Disclaimer

Not affiliated with EcoFlow. Uses the official EcoFlow Open API and the same API as the EcoFlow mobile app.
Station control commands are sent at your own risk.

---

# EcoFlow Widget (українською)

Заряд станцій EcoFlow у треї Windows / рядку меню macOS. Один exe-файл без встановлення, українська та англійська мови.

Завантаж останній випуск у [Releases](https://github.com/dinoxtech/EcoFlowWidget/releases), розпакуй і запусти.
У Налаштуваннях → «Підключення» введи email і пароль від застосунку EcoFlow — станції підтягнуться самі.
Файл `config.json` нікому не передавай: там твої ключі.
