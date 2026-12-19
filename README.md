# One Day

A local-first focus timer, screen time tracker, and daily todo app for **Windows** and **Android** — with zero cloud tracking.

## Features

- **Focus Timer & Floating Pill**: Compact always-on-top timer pill with quick category switching (`Building`, `Learning`, `Gaming`, `Chilling`), pause/resume, `+5m`, and an expandable **Daily Todo** checklist.
- **Daily Todo List**: Add recurring daily habits (reset automatically every day) alongside today-only tasks, accessible from both the Dashboard and the floating Timer Pill.
- **Local Screen Time & Website Tracking**: Tracks active desktop apps locally in SQLite, with an optional browser extension (`extension/`) for per-site breakdown via `127.0.0.1:47321`.
- **Android Companion App (`android/`)**: Reads on-device Digital Wellbeing / `UsageStatsManager` data with native app icons and syncs two-way with the Desktop app over **localhost / local Wi-Fi** (no external servers).
- **Separate or Combined Views**: Toggle between **Desktop**, **Phone**, and **All** (grouping matching apps/websites like Instagram across phone and desktop) on both platforms.
- **Optional Google Tasks & Calendar**: Connect your Google account to pull upcoming tasks and calendar events into your focus list.

---

## Install

- **Windows (Microsoft Store)**: [Get One Day on the Microsoft Store](https://apps.microsoft.com/detail/9PC4Q2XLJVRW)
- **Android (APK)**: [Download the latest `OneDay-Android.apk`](https://github.com/itsMathew/oneday/releases/latest/download/OneDay-Android.apk) *(or view all assets on [GitHub Releases](https://github.com/itsMathew/oneday/releases/latest))*
- **Browser Extension (optional)**:
  - **Firefox / Zen**: [Install OneDay Companion from Firefox Add-ons](https://addons.mozilla.org/en-US/firefox/addon/oneday-companion)
  - **Chrome / Edge / Brave**: Load the [`extension/`](./extension) folder manually as an unpacked extension (`chrome://extensions` → Developer mode → Load unpacked) to include website domains in Desktop screen time.

### Local Phone ↔ Desktop Sync

No cloud account is needed. Both apps communicate directly on your local network (`TCP 47322` + `UDP 47323` auto-discovery):

- **Same Wi-Fi**: Open **Local Sync** on Android and tap **Auto-Detect Desktop IP**, then **Sync Now**.
- **USB Cable**: Run `adb reverse tcp:47322 tcp:47322` on your PC and sync to `http://127.0.0.1:47322`.
- **Android Studio Emulator**: Use `http://10.0.2.2:47322` (or tap **Auto-Detect Desktop IP**).

---

## Build & Run From Source

### Prerequisites

- **Desktop**: [Node.js](https://nodejs.org/) (v20+), [Rust](https://rustup.rs/), and Microsoft Edge WebView2 (preinstalled on Windows 10/11).
- **Android** *(optional)*: JDK 17 and Android SDK (API 35) or [Android Studio](https://developer.android.com/studio).

### 1. Desktop App (Tauri + React)

```powershell
# Clone the repository
git clone https://github.com/itsMathew/oneday.git
cd oneday

# Install frontend dependencies
npm install

# Run in development mode
npm run tauri dev

# Or build a production binary
npm run tauri build
```

### 2. Android App (Kotlin + Jetpack Compose)

Open the [`android/`](./android) directory in **Android Studio** and run on a device/emulator, or build from the command line with Gradle 8.13+:

```powershell
gradle -p android assembleDebug
```

For a signed release APK, copy [`.env.example`](./.env.example) and set `ANDROID_KEYSTORE_PATH`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD`, then run:

```powershell
gradle -p android assembleRelease
```

### 3. Self-Hosting the Google OAuth Backend *(Optional)*

Only needed if you want to run your own Google Tasks & Calendar OAuth proxy instead of the default hosted endpoint:

```powershell
cd server
cp .env.example .env   # Fill in GOOGLE_CLIENT_ID and GOOGLE_CLIENT_SECRET
npm install
npm run dev
```

Then set `ONEDAY_BACKEND_URL=http://127.0.0.1:8787` when running or building the desktop app.
