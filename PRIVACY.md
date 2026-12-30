# Privacy

Desktop Widgets has no accounts, no telemetry, no adverts and no server of its own.

## What it never does

- Read passwords, tokens, cookies, browser data or any credential file.
- Read your clipboard. Some widgets *copy* to it when you click them.
- Record sound. The visualiser reads one loudness number from Windows.
- Record your screen. The colour picker reads one pixel, and only after you click it.
- Ask for administrator rights.

## What stays on your PC

Everything you type and every setting is saved in `%APPDATA%\DesktopWidgets\config.json`, as plain text.
Do not keep passwords in a note.

## AI limits

These widgets read what the desktop apps already write to your disk, and nothing else:

| App | File | What is used |
| --- | --- | --- |
| Claude | `plan-usage-history.json` in the Claude desktop data folder | Time and percentage used |
| ChatGPT / Codex | Session logs in `%USERPROFILE%\.codex\sessions` | Only the `rate_limits` part of `token_count` records |

Codex session logs also contain your conversations. The widget searches the last 1 MB of a log for the
limit records, keeps the percentages and reset times, and discards the rest. Nothing is sent anywhere.
The code is in [`src/platform/ai.rs`](src/platform/ai.rs).

Neither file is a documented format, so an app update may stop a widget working until it is adapted.

## Internet use

The app goes online only while a widget that needs it is on your desktop. Requests are HTTPS, carry no
cookies or identifiers, and go directly to the service, which will see your IP address as any website does.

| Widgets | Service | What is sent |
| --- | --- | --- |
| Weather, air quality, pollen | open-meteo.com | The town you typed, then its coordinates |
| News feed | The feeds and websites you add (BBC News at first) | Nothing |
| Lyrics, and Now playing once you turn lyrics on | lrclib.net | The title and artist of what is playing |
| Hacker News | hn.algolia.com | Nothing |
| Wikipedia today, On this day | en.wikipedia.org | Today's date |
| GitHub project, Latest release | api.github.com | The project name |
| Crypto | api.coingecko.com | The currency |
| Exchange rate | api.frankfurter.dev | The currencies |
| Public holidays | date.nager.at | The country code |
| Earthquakes | earthquake.usgs.gov | Nothing |
| Space station | api.wheretheiss.at | Nothing |
| Rocket launches | ll.thespacedevs.com | Nothing |
| Dad joke | icanhazdadjoke.com | Nothing |
| Site monitor, Ping | The address you choose (example.com, one.one.one.one at first) | Nothing |

Web search opens your own browser.
