<div align="center">

<img src="assets/icon.png" width="88" alt="">

# Desktop Widgets

**170 small, fast widgets for your Windows 10 or 11 desktop.**<br>
Free, open source and private.

[![Download](https://img.shields.io/github/v/release/TyLinfoot/desktop-widgets?label=download&color=60a5fa)](https://github.com/TyLinfoot/desktop-widgets/releases/latest)
[![CI](https://github.com/TyLinfoot/desktop-widgets/actions/workflows/ci.yml/badge.svg)](https://github.com/TyLinfoot/desktop-widgets/actions/workflows/ci.yml)
[![MIT License](https://img.shields.io/badge/license-MIT-34d399)](LICENSE)
![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-a78bfa)

[**Download**](https://github.com/TyLinfoot/desktop-widgets/releases/latest) ·
[How to use it](#how-to-use-it) ·
[All 170 widgets](#all-170-widgets) ·
[Questions](#questions) ·
[Make a widget](CONTRIBUTING.md)

![Widgets for clocks, weather, music, to-do lists, system charts, games and more](docs/widgets.jpg)

</div>

## Why this one

- **Tiny.** One file of about 1.1 MB, written in Rust. No browser engine and no background service.
- **Quiet.** Widgets sleep while they are covered. A clock, calendar and to-do list idle at 0% CPU.
- **Private.** No account, adverts or telemetry, and it never touches passwords or sign-in data. [How it works](PRIVACY.md).
- **No admin rights**, to install it or to run it.
- **Out of the way.** Widgets live on the desktop, behind your windows, never on top of them.

[![Resizing, ticking off a to-do list, feeding the desktop pet](docs/preview.webp)](https://github.com/TyLinfoot/desktop-widgets/releases/download/v0.2.2/desktop-widgets-short.mp4)

Trailers, with sound: [36 seconds](https://github.com/TyLinfoot/desktop-widgets/releases/download/v0.2.2/desktop-widgets-short.mp4) or [85 seconds](https://github.com/TyLinfoot/desktop-widgets/releases/download/v0.2.2/desktop-widgets-long.mp4).

## Install

You need 64-bit Windows 10 or 11. Get one of these from the
[latest release](https://github.com/TyLinfoot/desktop-widgets/releases/latest):

| File | Choose it if |
| --- | --- |
| `DesktopWidgets-…-setup.exe` | You want it installed, with a Start menu entry. It installs for you only. |
| `DesktopWidgets-…-portable.exe` | You want one file to run from anywhere, with nothing installed. |

**If Windows says it "protected your PC":** releases are not code-signed yet, so SmartScreen may not recognise
them. Choose **More info**, then **Run anyway**. To check your download first, compare it with `SHA256SUMS.txt`:

```powershell
Get-FileHash .\DesktopWidgets-*-setup.exe
```

**Update:** right-click any widget and choose **Quit Desktop Widgets**, then run the new version. Your widgets carry over.

**Uninstall:** use **Settings → Apps → Installed apps** in Windows. It asks before deleting your notes and lists.
For the portable version, turn off **Start with Windows** in its settings, quit it, and delete the file. Your
widgets are in `%APPDATA%\DesktopWidgets`; delete that folder too if you do not want them.

## How to use it

The first time, you get a clock, a calendar and a to-do list, and the gallery opens. After that, the app runs in
the background. To open the gallery again, right-click any widget and choose **Add widgets**, start the app again, or
click its icon next to the Windows clock.

![The gallery](docs/gallery.png)

| To | Do this |
| --- | --- |
| **Add a widget** | Click one in the gallery, or drag it to where you want it. |
| **See your widgets** | Press <kbd>Win</kbd> + <kbd>D</kbd>. Press it again to bring your windows back. |
| **Move** | Drag it. Widgets snap into line with each other. |
| **Resize** | Drag an edge or a corner. Sides give it more or less room, corners scale it, and <kbd>Shift</kbd> frees a corner. |
| **Change** | Right-click it, or point at it and click the gear. Each widget has its own options, colour and background. |
| **Remove** | Click the red cross, which shows while the gallery is open. You can undo it for a few seconds. |
| **Lock in place** | Right-click a widget, or lock them all from the tray icon. |
| **Hide for now** | Right-click the tray icon, then **Hide widgets**. |

**Settings**, at the bottom left of the gallery, has the theme, accent colour, opacity, size, your town for the
weather, 12 or 24-hour time, units, and **Start with Windows**.

### Good to know

- **Weather:** type your town in Settings once and every weather widget uses it.
- **News:** the News feed widget starts with BBC News. Click its **+** to add any website or RSS link.
- **Lyrics:** add the Lyrics widget, or click **Lyrics** on Now playing. They come from [LRCLIB](https://lrclib.net),
  so not every song has them.
- **AI limits:** these show how much of your Claude and ChatGPT allowance you have used, from what their desktop
  apps already record on your PC, and never from your login.
  - **Claude** needs the Claude desktop app, which notes your 5-hour and weekly percentages while it is open, but
    not when they reset.
  - **ChatGPT** needs Codex in the ChatGPT desktop app. It covers Codex limits, not ordinary chat messages.
  - Neither is an official interface, so an update to those apps can break them.

## All 170 widgets

<details>
<summary><b>Show the full list</b></summary>

| Group | Widgets |
| --- | --- |
| **Clocks** (16) | Digital clock, Stacked clock, Analog clock, Roman clock, Flip clock, LED clock, Word clock, Ring clock, Binary clock, 24-hour dial, World clock, City clock, UTC clock, Unix time, Beat time, Colour clock |
| **Timers** (10) | Stopwatch, Timer, Pomodoro, Workout intervals, Alarm, Eye break, Event countdown, Days since, Chess clock, Breathing guide |
| **Calendar** (18) | Month calendar, Today, Week strip, Three months, Agenda, Birthdays, Public holidays, Week number, Year progress, Month progress, Week progress, Day progress, Time progress, Year in dots, Workday, Weekend countdown, Moon phase, Seasons |
| **Productivity** (16) | To-do list, Sticky note, Today’s focus, Top three, Daily checklist, Shopping list, Reading list, Habit tracker, Counter, Water tracker, Goal bars, Savings goal, Priority matrix, Mini board, Mood log, Daily quote |
| **Weather** (16) | Weather now, Weather dashboard, Hourly forecast, Daily forecast, Temperature chart, Chance of rain, Feels like, Wind, Sunrise & sunset, UV index, Humidity, Air pressure, Cloud cover, Visibility, Air quality, Pollen |
| **AI limits** (9) | AI limits, Claude limits, Claude session, Claude week, Claude history, ChatGPT limits, ChatGPT session, ChatGPT week, Limit resets |
| **System** (26) | Processor, Processor chart, Processor cores, Memory, Memory chart, Graphics card, Graphics chart, Graphics memory, System overview, Disk space, All drives, Disk activity, Network speed, Network chart, Connection, Ping, Battery, Uptime, Busiest apps, Hungriest apps, Process count, PC details, Recycle Bin, Lock keys, Displays, Power buttons |
| **Media** (8) | Now playing, Lyrics, Media buttons, Volume, Microphone, Sound visualiser, Photo frame, Slideshow |
| **News & web** (14) | News feed, Hacker News, Wikipedia today, On this day, GitHub project, Latest release, Crypto price, Crypto prices, Exchange rate, Site monitor, Earthquakes, Space station, Rocket launches, Dad joke |
| **Tools** (19) | Calculator, Unit converter, Number bases, Tip splitter, Dice, Coin flip, Random number, Decision maker, Magic 8 ball, Colour picker, Palette maker, App launcher, Quick folders, Settings shortcuts, Web search, Emoji board, Symbol board, Shortcut of the day, Text counter |
| **Games** (9) | Noughts & crosses, Minesweeper, 2048, Snake, Sliding puzzle, Pairs, Lights out, Repeat after me, Reaction test |
| **Scenes** (9) | Desktop pet, Desk plant, Game of Life, Starfield, Digital rain, Bubbles, Living landscape, Pixel pad, Text label |

</details>

## Questions

**Can a widget stay on top of other apps?**
No. They always stay on the desktop. Press <kbd>Win</kbd> + <kbd>D</kbd> to see them.

**I added a widget but cannot see it.**
It is probably behind your windows. Press <kbd>Win</kbd> + <kbd>D</kbd>. If it is still missing, right-click the tray
icon and check that **Hide widgets** is off. **On my desktop**, in the gallery, lists every widget you have.

**Where is the tray icon?**
Windows may have tucked it behind the **^** arrow by the clock. Drag it out to keep it in view. If you use another
dock or taskbar, the icon may not show at all, but you do not need it: right-click any widget instead.

**Does it go online?**
Only for widgets that need it, such as weather and news, and only while they are on your desktop.
[PRIVACY.md](PRIVACY.md) lists every service and exactly what it is sent.

**How do I back up my widgets, or move them to another PC?**
Quit the app and copy `%APPDATA%\DesktopWidgets\config.json`. It is plain text, so do not keep passwords in a note.

**Something is wrong.**
[Open an issue](https://github.com/TyLinfoot/desktop-widgets/issues/new/choose) and say what you did and what happened.

## Build it yourself

Install [Rust](https://rustup.rs) and the Visual Studio C++ build tools, then:

```powershell
git clone https://github.com/TyLinfoot/desktop-widgets
cd desktop-widgets
cargo run --release        # build it and start it
.\installer\build.ps1      # make the portable .exe and the installer; needs NSIS
```

## Contribute

New widgets are welcome, and most take under 30 lines of Rust. [CONTRIBUTING.md](CONTRIBUTING.md) shows how to make
one and where everything is. You can also [suggest a widget](https://github.com/TyLinfoot/desktop-widgets/issues/new/choose).

## Credits

Weather by [Open-Meteo](https://open-meteo.com) (CC BY 4.0; its free service is for non-commercial use). Other sources
are listed in [PRIVACY.md](PRIVACY.md). Not affiliated with Microsoft, Anthropic or OpenAI.

[MIT License](LICENSE)
