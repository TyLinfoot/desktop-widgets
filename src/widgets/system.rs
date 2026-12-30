//! This PC: load, storage, network and power.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CAPITAL, VK_NUMLOCK, VK_SCROLL};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
};

use super::parts::{Gauge, body, chart_card, fit_rows, gauge, header, hint, meter, percent, ready, stat};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::icon;
use crate::options::{choice, text};
use crate::platform::{shell, sys, sys::bytes};
use crate::time::span;

const CLICK: u32 = 1;
const SLEEP: u32 = 2;
const LOCK: u32 = 3;
const SETTINGS: u32 = 4;
const DRIVE: u32 = 100;

const MEMORY_ICON: char = '\u{E964}';

pub const KINDS: &[Kind] = &[
    Kind::new("cpu", "Processor", "How busy the processor is.", &[Small, Strip, Mini], cpu).every(Second),
    Kind::new(
        "cpu-chart",
        "Processor chart",
        "Processor load over the last minute.",
        &[Wide, Small, Large],
        cpu_chart,
    )
    .every(Second),
    Kind::new("cores", "Processor cores", "A bar for every logical core.", &[Wide, Small], cores)
        .every(Second),
    Kind::new("memory", "Memory", "Memory in use and free.", &[Small, Strip, Mini, Wide], memory)
        .every(Second),
    Kind::new(
        "memory-chart",
        "Memory chart",
        "Memory use over the last minute.",
        &[Wide, Small],
        memory_chart,
    )
    .every(Second),
    Kind::new("gpu", "Graphics card", "How busy the graphics card is.", &[Small, Strip, Mini], gpu)
        .every(Second),
    Kind::new(
        "gpu-chart",
        "Graphics chart",
        "Graphics load over the last minute.",
        &[Wide, Small],
        gpu_chart,
    )
    .every(Second),
    Kind::new("gpu-memory", "Graphics memory", "Video memory in use.", &[Small, Strip, Mini], gpu_memory)
        .every(Ms(2000)),
    Kind::new(
        "system",
        "System overview",
        "Processor, memory, graphics and disk together.",
        &[Wide, Large, Tall],
        overview,
    )
    .every(Second),
    Kind::new("disk", "Disk space", "Free space on one drive.", &[Small, Strip, Mini, Wide], disk)
        .every(Minute)
        .opts(&[choice(
            "drive",
            "Drive",
            &["C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "S", "X", "Y", "Z"],
        )])
        .on(open_drive),
    Kind::new(
        "drives",
        "All drives",
        "Space on every drive; click one to open it.",
        &[Wide, Large, Tall],
        drives,
    )
    .every(Minute)
    .on(open_drive),
    Kind::new("disk-activity", "Disk activity", "Reading and writing speed.", &[Wide, Small], disk_activity)
        .every(Second),
    Kind::new("network", "Network speed", "Download and upload right now.", &[Small, Strip, Mini], network)
        .every(Second),
    Kind::new(
        "network-chart",
        "Network chart",
        "Traffic over the last minute.",
        &[Wide, Small, Large],
        network_chart,
    )
    .every(Second),
    Kind::new(
        "connection",
        "Connection",
        "Adapter, link speed and local address.",
        &[Small, Strip],
        connection,
    )
    .every(Ms(10_000))
    .on(copy_address),
    Kind::new("ping", "Ping", "How quickly a server answers.", &[Small, Mini, Strip], ping)
        .every(Ms(5000))
        .opts(&[text("host", "Server", "one.one.one.one")]),
    Kind::new("battery", "Battery", "Charge and time remaining.", &[Small, Strip, Mini, Wide], battery)
        .every(Ms(15_000)),
    Kind::new("uptime", "Uptime", "How long since the last restart.", &[Small, Mini], uptime).every(Minute),
    Kind::new(
        "top-cpu",
        "Busiest apps",
        "Which apps use the most processor time.",
        &[Wide, Large, Tall],
        top_cpu,
    )
    .every(Ms(3000)),
    Kind::new(
        "top-memory",
        "Hungriest apps",
        "Which apps use the most memory.",
        &[Wide, Large, Tall],
        top_memory,
    )
    .every(Ms(3000)),
    Kind::new("processes", "Process count", "Processes, threads and handles.", &[Small, Mini], processes)
        .every(Ms(5000)),
    Kind::new("specs", "PC details", "What is inside this PC.", &[Wide, Large], specs),
    Kind::new("recycle-bin", "Recycle Bin", "How full it is; click to empty.", &[Small, Mini], recycle_bin)
        .every(Minute)
        .on(empty_bin),
    Kind::new("lock-keys", "Lock keys", "Caps, Num and Scroll Lock lights.", &[Strip, Small], lock_keys)
        .every(Ms(500)),
    Kind::new("displays", "Displays", "Number of screens and total resolution.", &[Small, Mini], displays)
        .every(Minute),
    Kind::new("power", "Power buttons", "Lock, sleep or open power settings.", &[Strip, Small], power)
        .on(power_event),
];

fn load(c: &mut Canvas, glyph: char, title: &str, v: f32, note: &str) {
    let color = c.th.load(v);
    gauge(c, Gauge { glyph, title, fraction: v, value: &percent(v), note, color });
}

fn cpu(c: &mut Canvas, cx: &mut Cx) {
    let s = cx.sys.cpu();
    let peak = s.history.iter().copied().fold(0.0, f32::max);
    load(c, icon::CHIP, "Processor", s.now, &format!("Peak {}", percent(peak)));
}

fn cpu_chart(c: &mut Canvas, cx: &mut Cx) {
    let s = cx.sys.cpu();
    let color = c.th.accent;
    chart_card(c, icon::CHIP, "Processor", &percent(s.now), &[(&s, color)], 1.0);
}

fn cores(c: &mut Canvas, cx: &mut Cx) {
    let cores = cx.sys.cores();
    let r = header(c, icon::CHIP, &format!("{} logical cores", cores.len()));
    // Two rows keep the bars readable on many-core processors.
    let rows = if cores.len() > 16 { 2 } else { 1 };
    let cols = cores.len().div_ceil(rows).max(1);
    for (i, v) in cores.iter().enumerate() {
        let cell = r.cell(i, cols, rows, 4.0);
        c.fill(cell, 3.0, c.th.track);
        let h = (cell.h * v).max(2.0);
        c.fill(crate::geom::Rect { y: cell.bottom() - h, h, ..cell }, 3.0, c.th.load(*v));
    }
}

fn memory(c: &mut Canvas, cx: &mut Cx) {
    let m = cx.sys.memory();
    load(c, MEMORY_ICON, "Memory", m.fraction(), &format!("{} of {}", bytes(m.used), bytes(m.total)));
}

fn memory_chart(c: &mut Canvas, cx: &mut Cx) {
    let (s, m) = (cx.sys.memory_series(), cx.sys.memory());
    let color = c.th.accent;
    chart_card(c, MEMORY_ICON, "Memory", &format!("{} used", bytes(m.used)), &[(&s, color)], 1.0);
}

fn gpu(c: &mut Canvas, cx: &mut Cx) {
    let s = cx.sys.gpu();
    let peak = s.history.iter().copied().fold(0.0, f32::max);
    load(c, icon::GAME, "Graphics", s.now, &format!("Peak {}", percent(peak)));
}

fn gpu_chart(c: &mut Canvas, cx: &mut Cx) {
    let s = cx.sys.gpu();
    let color = c.th.accent;
    chart_card(c, icon::GAME, "Graphics", &percent(s.now), &[(&s, color)], 1.0);
}

fn gpu_memory(c: &mut Canvas, cx: &mut Cx) {
    let (used, total) = cx.sys.gpu_memory();
    if total == 0 {
        return stat(c, icon::GAME, "Video memory", "—", "Shares main memory");
    }
    let v = used as f32 / total as f32;
    load(c, icon::GAME, "Video memory", v, &format!("{} of {}", bytes(used), bytes(total)));
}

fn overview(c: &mut Canvas, cx: &mut Cx) {
    let system = cx.sys.drives().into_iter().find(|d| d.letter == 'C').map_or(0.0, |d| d.used_fraction());
    let rows = [
        ("Processor", cx.sys.cpu().now),
        ("Memory", cx.sys.memory().fraction()),
        ("Graphics", cx.sys.gpu().now),
        ("Disk C:", system),
    ];
    let r = body(c);
    for (i, (label, v)) in rows.into_iter().enumerate() {
        let color = c.th.load(v);
        meter(c, r.row(i, rows.len(), 2.0), label, &percent(v), v, color);
    }
}

fn disk(c: &mut Canvas, cx: &mut Cx) {
    let letter = cx.opt("drive").to_owned();
    let title = format!("Disk {letter}:");
    let Some(d) = cx.sys.drives().into_iter().find(|d| letter.starts_with(d.letter)) else {
        return hint(c, icon::DISK, &title, "This drive is not connected. Pick another in options.", None);
    };
    load(c, icon::DISK, &title, d.used_fraction(), &format!("{} free", bytes(d.free)));
    c.hit(c.bounds(), DRIVE + (d.letter as u32 - 'A' as u32));
}

fn drives(c: &mut Canvas, cx: &mut Cx) {
    let all = cx.sys.drives();
    let r = header(c, icon::DISK, "Drives");
    let rows = fit_rows(r, 32.0, all.len());
    for (i, d) in all.iter().take(rows).enumerate() {
        let row = r.row(i, rows, 0.0);
        let label = if d.name.is_empty() || c.w < 200.0 {
            format!("{}:", d.letter)
        } else {
            format!("{}: {}", d.letter, d.name)
        };
        let color = c.th.load(d.used_fraction());
        meter(c, row, &label, &format!("{} free", bytes(d.free)), d.used_fraction(), color);
        c.hit(row, DRIVE + (d.letter as u32 - 'A' as u32));
    }
}

fn open_drive(cx: &mut Cx, event: Event) {
    if let Event::Click { id: id @ DRIVE.., .. } = event
        && let Some(letter) = char::from_u32('A' as u32 + id - DRIVE)
    {
        cx.act(|| shell::open(&format!("{letter}:\\")));
    }
}

fn rate(v: f32) -> String {
    format!("{}/s", bytes(v as u64))
}

/// Two lines on one scale, so they can be compared.
fn two_way(c: &mut Canvas, glyph: char, title: &str, a: (&str, &sys::Series), b: (&str, &sys::Series)) {
    let max = a.1.history.iter().chain(&b.1.history).copied().fold(10_240.0, f32::max);
    let value = format!("{} {}   {} {}", a.0, rate(a.1.now), b.0, rate(b.1.now));
    let (first, second) = (c.th.accent, c.th.warn);
    chart_card(c, glyph, title, &value, &[(a.1, first), (b.1, second)], max);
}

fn disk_activity(c: &mut Canvas, cx: &mut Cx) {
    let (read, write) = cx.sys.disk_io();
    two_way(c, icon::DISK, "Disk activity", ("R", &read), ("W", &write));
}

fn network(c: &mut Canvas, cx: &mut Cx) {
    let (down, up) = cx.sys.network();
    let r = header(c, icon::NETWORK, "Network");
    let strip = c.h < 100.0 && c.w > 200.0;
    for (i, (arrow, v)) in [("↓", down.now), ("↑", up.now)].into_iter().enumerate() {
        let mut cell = if strip { r.col(i, 2, 10.0) } else { r.row(i, 2, 0.0) };
        let size = if c.h < 100.0 { 17.0 } else { 22.0 };
        c.text(arrow, cell.cut_left(22.0), t(size).semibold().accent());
        c.text(&rate(v), cell, t(size).semibold().fit());
    }
}

fn network_chart(c: &mut Canvas, cx: &mut Cx) {
    let (down, up) = cx.sys.network();
    two_way(c, icon::NETWORK, "Network", ("↓", &down), ("↑", &up));
}

fn connection(c: &mut Canvas, cx: &mut Cx) {
    let Some((name, speed, address)) = cx.sys.connection() else {
        return stat(c, icon::NETWORK, "Connection", "Offline", "No network adapter is connected");
    };
    let speed = match speed {
        s if s >= 1_000_000_000 => format!("{} Gbps", s as f32 / 1e9),
        s => format!("{} Mbps", s / 1_000_000),
    };
    stat(c, icon::NETWORK, &name, &address, &format!("{speed} · click to copy"));
    c.hit(c.bounds(), CLICK);
}

fn copy_address(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event
        && let Some((_, _, address)) = cx.sys.connection()
    {
        cx.copy(&address);
    }
}

/// Times a TCP connection, since real pings may be blocked and need raw sockets.
fn connect_time(host: &str) -> Option<Value> {
    let address = (host, 443).to_socket_addrs().ok()?.next()?;
    let start = Instant::now();
    TcpStream::connect_timeout(&address, Duration::from_secs(3)).ok()?;
    Some(json!(start.elapsed().as_secs_f32() * 1000.0))
}

fn ping(c: &mut Canvas, cx: &mut Cx) {
    let host = cx.opt("host").trim().to_owned();
    let target = host.clone();
    let v = ready!(
        c,
        icon::NETWORK,
        "Ping",
        cx.job(&format!("ping/{host}"), 5, "18", move || connect_time(&target))
    );
    stat(c, icon::NETWORK, "Ping", &format!("{:.0} ms", v.as_f64().unwrap_or(0.0)), &host);
}

fn battery(c: &mut Canvas, cx: &mut Cx) {
    let Some(b) = cx.sys.battery() else {
        return stat(c, icon::BATTERY, "Battery", "None", "This PC runs on mains power");
    };
    let note = match b.seconds_left {
        _ if b.charging => "Charging".into(),
        _ if b.plugged_in => "Plugged in".into(),
        Some(s) => format!("{} left", span(s)),
        None => "On battery".to_owned(),
    };
    let color = match b.level {
        _ if b.plugged_in => c.th.good,
        l if l <= 0.15 => c.th.bad,
        l if l <= 0.3 => c.th.warn,
        _ => c.th.accent,
    };
    let g = Gauge {
        glyph: icon::BATTERY,
        title: "Battery",
        fraction: b.level,
        value: &percent(b.level),
        note: &note,
        color,
    };
    gauge(c, g);
}

fn uptime(c: &mut Canvas, cx: &mut Cx) {
    stat(c, icon::CLOCK, "Uptime", &span(cx.sys.uptime_seconds()), "since the last restart");
}

const PROCESS_SAMPLE: &str = r#"{"cpu": [["Browser", 0.124], ["Code editor", 0.081], ["Music", 0.022], ["Mail", 0.011],
    ["Chat", 0.008], ["Explorer", 0.004]], "memory": [["Browser", 3221225472], ["Code editor", 1610612736],
    ["Chat", 734003200], ["Mail", 419430400], ["Music", 314572800], ["Explorer", 157286400]]}"#;

fn top(c: &mut Canvas, cx: &mut Cx, glyph: char, title: &str, key: &str, show: fn(f64) -> String) {
    let data = ready!(c, glyph, title, cx.job("processes", 3, PROCESS_SAMPLE, sys::top_processes));
    let list = data[key].as_array().map_or(&[][..], Vec::as_slice);
    let most = list.first().and_then(|p| p[1].as_f64()).unwrap_or(1.0).max(1e-9);
    let mut r = header(c, glyph, title);
    for p in list.iter().take(fit_rows(r, 26.0, 8)) {
        let mut row = r.cut_top(26.0);
        let v = p[1].as_f64().unwrap_or(0.0);
        // The bar sits behind the text to save space.
        c.fill(
            crate::geom::Rect { w: row.w * (v / most) as f32, ..row.pad(0.0, 2.0) },
            5.0,
            c.th.accent.alpha(0.2),
        );
        c.text(&show(v), row.cut_right(62.0), t(12.0).dim().right());
        row.cut_left(7.0);
        c.text(p[0].as_str().unwrap_or(""), row, t(13.0));
    }
}

fn top_cpu(c: &mut Canvas, cx: &mut Cx) {
    top(c, cx, icon::CHIP, "Busiest apps", "cpu", |v| format!("{:.1}%", v * 100.0));
}

fn top_memory(c: &mut Canvas, cx: &mut Cx) {
    top(c, cx, MEMORY_ICON, "Hungriest apps", "memory", |v| bytes(v as u64));
}

fn processes(c: &mut Canvas, cx: &mut Cx) {
    let (processes, threads, handles) = cx.sys.counts();
    stat(
        c,
        icon::CHIP,
        "Processes",
        &processes.to_string(),
        &format!("{threads} threads, {handles} handles"),
    );
}

fn specs(c: &mut Canvas, cx: &mut Cx) {
    let rows = cx.sys.specs();
    let r = body(c);
    for (i, (label, value)) in rows.iter().enumerate() {
        let mut row = r.row(i, rows.len(), 0.0);
        c.text(label, row.cut_left(76.0), t(12.0).dim());
        c.text(value, row, t(13.0).semibold());
    }
}

fn recycle_bin(c: &mut Canvas, cx: &mut Cx) {
    let data = ready!(
        c,
        icon::TRASH,
        "Recycle Bin",
        cx.job("recycle-bin", 60, r#"{"items": 23, "bytes": 1503238553}"#, shell::recycle_bin)
    );
    let count = data["items"].as_i64().unwrap_or(0);
    if count == 0 {
        return stat(c, icon::TRASH, "Recycle Bin", "Empty", "");
    }
    let note = format!("{count} items · click to empty");
    stat(c, icon::TRASH, "Recycle Bin", &bytes(data["bytes"].as_u64().unwrap_or(0)), &note);
    c.hit(c.bounds(), CLICK);
}

fn empty_bin(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        // Windows shows its own confirmation, on its own thread so widgets keep running.
        cx.act(|| {
            std::thread::spawn(|| {
                shell::empty_recycle_bin();
                crate::jobs::refresh("recycle-bin", std::time::Duration::ZERO);
            });
        });
    }
}

fn lock_keys(c: &mut Canvas, cx: &mut Cx) {
    let r = body(c);
    let keys = [("Caps", VK_CAPITAL), ("Num", VK_NUMLOCK), ("Scroll", VK_SCROLL)];
    for (i, (name, vk)) in keys.into_iter().enumerate() {
        let cell = if c.w > 200.0 { r.col(i, 3, 8.0) } else { r.row(i, 3, 8.0) };
        let on = if cx.preview { i == 1 } else { shell::key_on(vk.0) };
        c.fill(cell, 10.0, if on { c.th.accent } else { c.th.track });
        let ink = if on { c.th.accent.ink() } else { c.th.dim };
        c.text(name, cell, t(14.0).semibold().center().color(ink));
    }
}

fn displays(c: &mut Canvas, cx: &mut Cx) {
    let metric = |m| unsafe { GetSystemMetrics(m) };
    let (n, w, h) = if cx.preview {
        (2, 4480, 1440)
    } else {
        (metric(SM_CMONITORS), metric(SM_CXVIRTUALSCREEN), metric(SM_CYVIRTUALSCREEN))
    };
    stat(c, '\u{E7F4}', "Displays", &n.to_string(), &format!("{w} × {h} in total"));
}

fn power(c: &mut Canvas, _: &mut Cx) {
    let r = body(c);
    let buttons =
        [("Lock", icon::LOCK, LOCK), ("Sleep", icon::MOON, SLEEP), ("Power", icon::POWER, SETTINGS)];
    for (i, (label, glyph, id)) in buttons.into_iter().enumerate() {
        let mut cell = if c.w > 200.0 { r.col(i, 3, 8.0) } else { r.row(i, 3, 6.0) };
        c.fill(cell, 10.0, c.th.track);
        c.hit(cell, id);
        cell.cut_left(10.0);
        c.icon(glyph, cell.cut_left(22.0), 15.0, c.th.accent);
        c.text(label, cell, t(13.0).semibold().center());
    }
}

fn power_event(cx: &mut Cx, event: Event) {
    if let Event::Click { id, .. } = event {
        cx.act(|| match id {
            LOCK => shell::lock(),
            SLEEP => shell::sleep(),
            _ => shell::open("ms-settings:powersleep"),
        });
    }
}
