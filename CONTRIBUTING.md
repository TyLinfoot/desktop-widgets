# Contributing

You need [Rust](https://rustup.rs) and the Visual Studio C++ build tools with a Windows SDK.

```powershell
cargo run                    # start the app
cargo test                   # includes drawing and clicking every widget at every size
cargo clippy --all-targets
cargo fmt
cargo test -- --ignored      # the few that need the internet
cargo run --example contact_sheet -- out   # a PNG of every widget, to check by eye
cargo run --release --example bench        # how long each takes to draw
```

Set `DESKTOP_WIDGETS_HOME` to a folder to keep a development copy, and its settings, apart from your own.

## Where things are

| Path | What it does |
| --- | --- |
| `src/widgets/` | Every widget, one file per gallery group |
| `src/widgets/parts.rs` | Shared headers, gauges, charts and lists |
| `src/canvas.rs` | Drawing (software Direct2D) |
| `src/platform/` | Safe wrappers over Windows: system readings, audio, HTTP, AI limits |
| `src/jobs.rs` | Slow work off the main thread, with a shared cache |
| `src/app.rs` | Which widgets are open, and what input and time do to them |
| `src/window.rs` | Window procedures, menus and other raw Windows calls |
| `src/arrange.rs` | Moving, resizing and removing |
| `src/panel.rs` | The gallery and options windows |

## Adding a widget

A widget is an entry in its group's `KINDS` list and a function that draws it from scratch each time:

```rust
Kind::new("tea", "Tea timer", "Cups of tea today.", &[Small, Mini], tea)
    .sample(r#"{"cups": 3}"#)   // example content for the gallery
    .on(tea_event),

fn tea(c: &mut Canvas, cx: &mut Cx) {
    stat(c, icon::CLOCK, "Tea", &cx.int("cups").to_string(), "Click to add a cup");
    c.hit(c.bounds(), 1);       // makes the card clickable, with id 1
}

fn tea_event(cx: &mut Cx, event: Event) {
    if let Event::Click { id: 1, .. } = event {
        cx.set("cups", cx.int("cups") + 1);   // saved automatically
    }
}
```

That is all: the gallery, options window, saving and tests pick it up from the list.

- `.every(Second)` redraws on a schedule. Use the slowest that works; covered widgets are skipped.
- `.opts(&[...])` adds settings. Read them with `cx.opt("key")`.
- `.keys()` sends `Event::Key` to the widget once it has been clicked.
- `cx.flash("Copied")` shows a short message. A test checks that no click goes unanswered.
- Widgets can be stretched to any size above their smallest, so lay out from `c.w` and `c.h`.
- `cx.json(url, seconds, sample)` fetches from the web in the background, and `ready!` handles waiting.
- Use colours from `c.th` so that every theme works.

## House rules

1. **No credentials.** Nothing may read passwords, tokens, cookies or sign-in files, or call private APIs.
2. **No admin rights**, services or drivers.
3. **Anything that changes the PC or opens something goes through `cx.act`**, so previews and tests are safe.
4. **New online services** must be free, keyless and HTTPS, and be listed in `PRIVACY.md`.
5. **Think twice before adding a dependency.** There are three, and the download is about 1 MB.
6. Never change a widget's `id`: people's saved desktops refer to it.

## Releasing

Set the version in `Cargo.toml`, `assets/app.rc` and `assets/app.manifest`, and describe it in `CHANGELOG.md`. Then
push a tag such as `v0.2.1`, and GitHub builds and publishes the release.
