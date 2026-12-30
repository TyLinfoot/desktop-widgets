//! News and public data. Every source is free, needs no account and is contacted only while
//! a widget that uses it is on the desktop. `PRIVACY.md` lists them all.

use serde_json::{Value, json};

use super::parts::{fit_rows, header, header_with, hint, ready, stat};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::jobs::Fetched;
use crate::options::{choice, list, text};
use crate::platform::http::{self, encode};
use crate::time::{DateTime, ago, span};

const REFRESH: u32 = 1;
const ADD: u32 = 2;
const BACK: u32 = 3;
const FORWARD: u32 = 4;
const DROP: u32 = 5;
const LINK: u32 = 100;

const FEED_HINT: &str = "Paste an RSS link or a website";
const FEEDS: &[(&str, &str)] = &[
    ("BBC News", "https://feeds.bbci.co.uk/news/rss.xml"),
    ("BBC Sport", "https://feeds.bbci.co.uk/sport/rss.xml"),
    ("The Guardian", "https://www.theguardian.com/international/rss"),
    ("NPR", "https://feeds.npr.org/1001/rss.xml"),
    ("Ars Technica", "https://feeds.arstechnica.com/arstechnica/index"),
    ("The Verge", "https://www.theverge.com/rss/index.xml"),
    ("NASA", "https://www.nasa.gov/feed/"),
    ("xkcd", "https://xkcd.com/rss.xml"),
];

pub const KINDS: &[Kind] = &[
    Kind::new(
        "news",
        "News feed",
        "Headlines from any website or RSS feed you add.",
        &[Large, Wide, Tall],
        news,
    )
    .every(Minute)
    .opts(&[list("feeds", "Feeds", FEED_HINT, FEEDS)])
    .on(news_event),
    Kind::new("hacker-news", "Hacker News", "The front page of Hacker News.", &[Large, Wide], hacker_news)
        .every(Minute)
        .on(open_link),
    Kind::new("wikipedia", "Wikipedia today", "Today’s featured article.", &[Wide, Large], wikipedia)
        .every(Minute)
        .on(open_link),
    Kind::new("on-this-day", "On this day", "What happened on this date.", &[Wide, Large], on_this_day)
        .every(Minute)
        .on(open_link),
    Kind::new("github", "GitHub project", "Stars, forks and open issues.", &[Small, Wide], github)
        .every(Minute)
        .opts(&[text("repo", "Project (owner/name)", "rust-lang/rust")])
        .on(open_link),
    Kind::new(
        "release",
        "Latest release",
        "The newest version of a GitHub project.",
        &[Small, Strip],
        release,
    )
    .every(Minute)
    .opts(&[text("repo", "Project (owner/name)", "microsoft/PowerToys")])
    .on(open_link),
    Kind::new("crypto", "Crypto price", "One coin and its last 24 hours.", &[Small, Strip, Mini], crypto)
        .every(Minute)
        .opts(&[COIN, MONEY]),
    Kind::new("crypto-list", "Crypto prices", "The main coins at a glance.", &[Wide, Large], crypto_list)
        .every(Minute)
        .opts(&[MONEY]),
    Kind::new(
        "currency",
        "Exchange rate",
        "Daily European Central Bank rates.",
        &[Small, Strip, Mini],
        currency,
    )
    .every(Minute)
    .opts(&[
        text("amount", "Amount", "1"),
        choice("from", "From", &["GBP", "USD", "EUR", "JPY", "CHF", "AUD", "CAD", "SEK", "INR", "CNY"]),
        choice("to", "To", &["EUR", "USD", "GBP", "JPY", "CHF", "AUD", "CAD", "SEK", "INR", "CNY"]),
    ]),
    Kind::new("site-status", "Site monitor", "Whether a website is up.", &[Small, Mini, Strip], site_status)
        .every(Minute)
        .opts(&[text("url", "Website to watch", "example.com")]),
    Kind::new("earthquakes", "Earthquakes", "Strong quakes in the last day.", &[Wide, Large], earthquakes)
        .every(Minute)
        .on(open_link),
    Kind::new("space-station", "Space station", "Where the ISS is right now.", &[Wide, Small], space_station)
        .every(Ms(10_000)),
    Kind::new("launches", "Rocket launches", "The next launches worldwide.", &[Wide, Large], launches)
        .every(Minute),
    Kind::new("joke", "Dad joke", "Click for another. You have been warned.", &[Wide, Small], joke)
        .every(Minute)
        .on(joke_event),
];

const COIN: crate::options::Opt = choice(
    "coin",
    "Coin",
    &["Bitcoin", "Ethereum", "Solana", "Ripple", "Cardano", "Dogecoin", "Litecoin", "Polkadot"],
);
const MONEY: crate::options::Opt = choice("money", "Currency", &["USD", "GBP", "EUR", "JPY", "AUD", "CAD"]);

/// Links on the card, so that clicks know where to go.
#[derive(Default)]
struct Links {
    urls: Vec<String>,
    /// First headline shown, moved with the wheel.
    top: usize,
}

fn open_link(cx: &mut Cx, event: Event) {
    let links = cx.mem.of::<Links>();
    match event {
        Event::Click { id: id @ LINK.., .. } => {
            let url = links.urls.get((id - LINK) as usize).cloned();
            cx.open_url(&url.unwrap_or_default());
        }
        Event::Scroll(n) => links.top = links.top.saturating_add_signed(n as isize),
        _ => {}
    }
}

/// Clickable headlines with a small note each.
fn headlines(c: &mut Canvas, cx: &mut Cx, r: Rect, list: Vec<(String, String, String)>) {
    if list.is_empty() {
        return c.text("Nothing to show right now", r, t(12.0).dim().center());
    }
    let n = fit_rows(r, 40.0, list.len());
    let links = cx.mem.of::<Links>();
    links.top = links.top.min(list.len() - n);
    let top = links.top;
    for (i, (title, note, _)) in list.iter().enumerate().skip(top).take(n) {
        let mut row = r.row(i - top, n, 6.0);
        c.hit(row, LINK + i as u32);
        if !note.is_empty() {
            c.text(note, row.cut_top(14.0), t(11.0).dim());
        }
        c.text(title, row, t(13.0).wrap().top());
    }
    cx.mem.of::<Links>().urls = list.into_iter().map(|l| l.2).collect();
}

// --- Feeds ---

/// The text of the first `<tag>` in `xml`.
fn tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = xml.match_indices(&format!("<{tag}")).find_map(|(i, m)| {
        let rest = &xml[i + m.len()..];
        // Avoids <titleimage> when looking for <title>.
        rest.starts_with(['>', ' ', '\n', '\t']).then(|| rest.find('>').map(|e| &rest[e + 1..]))?
    })?;
    open.split_once(&format!("</{tag}>")).map(|p| p.0)
}

/// Plain text from feed markup: no CDATA wrapper, tags or entities.
fn plain(s: &str) -> String {
    let s = s.trim().trim_start_matches("<![CDATA[").trim_end_matches("]]>");
    let unescape = |s: &str| {
        [
            ("&lt;", "<"),
            ("&gt;", ">"),
            ("&quot;", "\""),
            ("&apos;", "'"),
            ("&#39;", "'"),
            ("&#039;", "'"),
            ("&#8217;", "’"),
            ("&#8216;", "‘"),
            ("&#8220;", "“"),
            ("&#8221;", "”"),
            ("&#8211;", "–"),
            ("&nbsp;", " "),
            ("&amp;", "&"),
        ]
        .iter()
        .fold(s.to_owned(), |s, (from, to)| s.replace(from, to))
    };
    let mut inside = false;
    let mut text = String::new();
    for ch in unescape(s).chars() {
        match ch {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => text.push(ch),
            _ => {}
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads RSS items or Atom entries as `{"name", "items": [[title, link]]}`.
fn parse_feed(xml: &str) -> Option<Value> {
    let (first, atom) = match (xml.find("<item"), xml.find("<entry")) {
        (Some(i), _) => (i, false),
        (None, Some(i)) => (i, true),
        _ => return None,
    };
    let name = tag(&xml[..first], "title").map(plain).unwrap_or_default();
    let items: Vec<_> = xml[first..]
        .split(if atom { "<entry" } else { "<item" })
        .skip(1)
        .take(20)
        .filter_map(|item| {
            let link = if atom {
                let start = item.find("<link")?;
                item[start..].split("href=\"").nth(1)?.split('"').next()?.to_owned()
            } else {
                plain(tag(item, "link")?)
            };
            Some(json!([plain(tag(item, "title")?), link.replace("&amp;", "&")]))
        })
        .collect();
    Some(json!({"name": name, "items": items}))
}

/// Turns what someone might paste into an address: "feed://x", "http://x" and "x.com" all work.
fn address(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
    let host = rest.split(['/', '?']).next()?;
    let ok = host.contains('.') && !host.starts_with('.') && !host.ends_with('.');
    (ok && !rest.contains(char::is_whitespace)).then(|| format!("https://{rest}"))
}

/// The feed a web page says it has.
fn feed_link(html: &str, page: &str) -> Option<String> {
    let link = html.split("<link").skip(1).map(|l| l.split('>').next().unwrap_or("")).find(|l| {
        l.contains("alternate") && (l.contains("application/rss+xml") || l.contains("application/atom+xml"))
    })?;
    let value = &link[link.find("href=")? + 5..];
    let quote = value.chars().next().filter(|q| matches!(q, '"' | '\''))?;
    let href = value[1..].split(quote).next()?.replace("&amp;", "&");
    if href.contains("://") {
        return address(&href);
    }
    if let Some(rest) = href.strip_prefix("//") {
        return address(rest);
    }
    let host = page.strip_prefix("https://")?.split('/').next()?;
    Some(format!("https://{host}/{}", href.trim_start_matches('/')))
}

/// Reads a feed, or finds the one belonging to a website. `{}` if there is none.
fn fetch_feed(url: &str) -> Option<Value> {
    let text = http::get_text(url)?;
    let found = || {
        let link = feed_link(&text, url).unwrap_or_else(|| format!("{}/feed", url.trim_end_matches('/')));
        parse_feed(&http::get_text(&link)?)
    };
    Some(parse_feed(&text).or_else(found).unwrap_or(json!({})))
}

/// The feeds to show, and which one is on the card.
fn feeds(cx: &mut Cx) -> (Vec<String>, usize) {
    if !cx.get("feeds").is_array() {
        // Version 0.1 had a single address.
        let first = Some(cx.str("url")).filter(|u| !u.is_empty()).unwrap_or(FEEDS[0].1).to_owned();
        cx.set("feeds", json!([first]));
    }
    let list = cx.opt_list("feeds");
    let shown = (cx.int("shown").max(0) as usize).min(list.len().saturating_sub(1));
    (list, shown)
}

fn news_event(cx: &mut Cx, event: Event) {
    let (mut list, shown) = feeds(cx);
    let go = |cx: &mut Cx, to: usize| {
        *cx.mem.of::<Links>() = Links::default();
        cx.set("shown", to);
    };
    match event {
        Event::Click { id: ADD, .. } => cx.ask(ADD, Rect::new(10.0, 8.0, 316.0, 36.0), FEED_HINT),
        Event::Click { id: BACK, .. } => go(cx, (shown + list.len() - 1) % list.len().max(1)),
        Event::Click { id: FORWARD, .. } => go(cx, (shown + 1) % list.len().max(1)),
        Event::Click { id: DROP, .. } if shown < list.len() => {
            list.remove(shown);
            cx.set("feeds", list);
            go(cx, shown.saturating_sub(1));
        }
        Event::Text { id: ADD, text, .. } if !text.trim().is_empty() => {
            let Some(url) = address(text) else { return cx.flash("That is not a web address") };
            let at = list.iter().position(|f| *f == url).unwrap_or(list.len());
            if at == list.len() {
                list.push(url);
                cx.set("feeds", list);
            }
            go(cx, at);
        }
        event => open_link(cx, event),
    }
}

fn news(c: &mut Canvas, cx: &mut Cx) {
    const SAMPLE: &str = r#"{"name": "News", "items": [["Council approves new riverside cycle route", ""],
        ["Scientists map a deep-sea reef for the first time", ""], ["Local library to open on Sundays", ""],
        ["Record turnout expected at summer festival", ""], ["Trains return to coastal line after repairs", ""],
        ["Museum finds lost letters in its own attic", ""]]}"#;
    let (list, shown) = feeds(cx);
    let buttons = [(icon::BACK, BACK), (icon::FORWARD, FORWARD), (icon::ADD, ADD)];
    let buttons = if list.len() > 1 { &buttons[..] } else { &buttons[2..] };
    let Some(feed) = list.get(shown) else {
        let r = header_with(c, icon::GLOBE, "News", buttons);
        c.text("Click to add a website or an RSS feed", r, t(13.0).dim().center().wrap());
        return c.hit(r, ADD);
    };
    // Options accept anything, so tidy up here too.
    let url = address(feed).unwrap_or_default();
    let known = FEEDS.iter().find(|f| f.1 == url).map(|f| f.0);
    let site = url.trim_start_matches("https://").trim_start_matches("www.");
    let site = known.unwrap_or(site.split('/').next().unwrap_or(feed));
    let wanted = url.clone();
    let data = match cx.job(&format!("feed/{url}"), 900, SAMPLE, move || fetch_feed(&wanted)) {
        Fetched::Ready(v) => v,
        Fetched::Loading => {
            let r = header_with(c, icon::GLOBE, site, buttons);
            return c.text("Loading…", r, t(12.0).dim().center());
        }
        Fetched::Failed => json!({"offline": true}).into(),
    };
    let name = known.or(data["name"].as_str().filter(|s| !s.is_empty())).unwrap_or(site);
    let mut r = header_with(c, icon::GLOBE, if cx.preview { "News" } else { name }, buttons);
    let Some(items) = data["items"].as_array() else {
        let text = match data["offline"] == true {
            true => format!("Could not reach {site}. It will be tried again."),
            false => format!("{site} does not seem to have a news feed."),
        };
        let foot = r.cut_bottom(30.0);
        c.button(foot.center(foot.w.min(150.0), 30.0), "Remove this feed", DROP);
        return c.text(&text, r, t(13.0).dim().center().wrap().fit());
    };
    let items = items.iter().map(|i| {
        let text = |n: usize| i[n].as_str().unwrap_or("").to_owned();
        (text(0), String::new(), text(1))
    });
    headlines(c, cx, r, items.collect());
}

fn hacker_news(c: &mut Canvas, cx: &mut Cx) {
    const SAMPLE: &str = r#"{"hits": [{"title": "Show HN: A tiny widget app written in Rust", "points": 412, "num_comments": 133},
        {"title": "Why software rendering is making a comeback", "points": 287, "num_comments": 94},
        {"title": "The history of the desktop gadget", "points": 190, "num_comments": 71},
        {"title": "Ask HN: What do you keep on your desktop?", "points": 154, "num_comments": 208},
        {"title": "A visual guide to Direct2D", "points": 98, "num_comments": 12}]}"#;
    let url = "https://hn.algolia.com/api/v1/search?tags=front_page&hitsPerPage=12";
    let data = ready!(c, icon::GLOBE, "Hacker News", cx.json(url, 600, SAMPLE));
    let list = data["hits"].as_array().into_iter().flatten().map(|h| {
        let id = h["objectID"].as_str().unwrap_or("");
        (
            h["title"].as_str().unwrap_or("").to_owned(),
            format!("{} points · {} comments", h["points"], h["num_comments"]),
            format!("https://news.ycombinator.com/item?id={id}"),
        )
    });
    let r = header(c, icon::GLOBE, "Hacker News");
    headlines(c, cx, r, list.collect());
}

fn wiki_url(cx: &Cx, kind: &str) -> String {
    let d = cx.now.date;
    match kind {
        "featured" => format!(
            "https://en.wikipedia.org/api/rest_v1/feed/featured/{}/{:02}/{:02}",
            d.year, d.month, d.day
        ),
        _ => format!(
            "https://en.wikipedia.org/api/rest_v1/feed/onthisday/selected/{:02}/{:02}",
            d.month, d.day
        ),
    }
}

fn wikipedia(c: &mut Canvas, cx: &mut Cx) {
    const SAMPLE: &str = r#"{"tfa": {"normalizedtitle": "Great auk", "extract": "The great auk was a flightless seabird that became extinct in the mid-19th century. It bred on rocky, remote islands with easy access to the ocean and plentiful food."}}"#;
    let url = wiki_url(cx, "featured");
    let data = ready!(c, icon::GLOBE, "Wikipedia today", cx.json(&url, 6 * 3600, SAMPLE));
    let article = &data["tfa"];
    let mut r = header(c, icon::GLOBE, "Wikipedia today");
    c.text(
        article["normalizedtitle"].as_str().unwrap_or("No article today"),
        r.cut_top(26.0),
        t(18.0).semibold().fit(),
    );
    c.text(article["extract"].as_str().unwrap_or(""), r, t(13.0).dim().wrap().top());
    let page = article["content_urls"]["desktop"]["page"].as_str().unwrap_or("");
    cx.mem.of::<Links>().urls = vec![page.to_owned()];
    c.hit(c.bounds(), LINK);
}

fn on_this_day(c: &mut Canvas, cx: &mut Cx) {
    const SAMPLE: &str = r#"{"selected": [{"year": 1885, "text": "The Statue of Liberty arrives in New York Harbor."},
        {"year": 1631, "text": "Mumtaz Mahal dies; the Taj Mahal is built as her tomb."},
        {"year": 1462, "text": "The Night Attack takes place at Târgoviște."},
        {"year": 1939, "text": "The last public guillotining in France takes place."}]}"#;
    let url = wiki_url(cx, "onthisday");
    let data = ready!(c, icon::CALENDAR, "On this day", cx.json(&url, 6 * 3600, SAMPLE));
    let list = data["selected"].as_array().into_iter().flatten().map(|e| {
        let page = e["pages"][0]["content_urls"]["desktop"]["page"].as_str().unwrap_or("");
        (e["text"].as_str().unwrap_or("").to_owned(), e["year"].to_string(), page.to_owned())
    });
    let r = header(c, icon::CALENDAR, &format!("On this day · {}", cx.now.date.short()));
    headlines(c, cx, r, list.collect());
}

// --- GitHub ---

/// A safe `owner/name`, also accepting a pasted address.
fn repo(cx: &Cx) -> Option<String> {
    let path =
        cx.opt("repo").trim().trim_start_matches("https://github.com/").trim_end_matches('/').to_owned();
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let (owner, name) = path.split_once('/')?;
    (ok(owner) && ok(name)).then_some(path)
}

const BAD_REPO: &str = "Enter a project as owner/name in Options.";

fn compact(n: f64) -> String {
    match n {
        n if n >= 1e6 => format!("{:.1}M", n / 1e6),
        n if n >= 1e4 => format!("{:.0}k", n / 1e3),
        n if n >= 1e3 => format!("{:.1}k", n / 1e3),
        n => format!("{n:.0}"),
    }
}

fn github(c: &mut Canvas, cx: &mut Cx) {
    let Some(repo) = repo(cx) else { return hint(c, icon::STAR, "GitHub", BAD_REPO, None) };
    let sample = r#"{"stargazers_count": 98400, "forks_count": 12700, "open_issues_count": 9800}"#;
    let data =
        ready!(c, icon::STAR, &repo, cx.json(&format!("https://api.github.com/repos/{repo}"), 1800, sample));
    let get = |key: &str| compact(data[key].as_f64().unwrap_or(0.0));
    let r = header(c, icon::STAR, repo.split('/').nth(1).unwrap_or(&repo));
    let rows = [("Stars", "stargazers_count"), ("Forks", "forks_count"), ("Issues", "open_issues_count")];
    for (i, (label, key)) in rows.into_iter().enumerate() {
        if c.w > 200.0 {
            let mut cell = r.col(i, 3, 8.0).center(r.w / 3.0, 64.0);
            c.text(&get(key), cell.cut_top(42.0), t(30.0).semibold().center().fit());
            c.text(label, cell, t(12.0).dim().center());
        } else {
            let mut row = r.row(i, 3, 0.0);
            c.text(&get(key), row.cut_right(66.0), t(18.0).semibold().right().fit());
            c.text(label, row, t(12.0).dim());
        }
    }
    cx.mem.of::<Links>().urls = vec![format!("https://github.com/{repo}")];
    c.hit(c.bounds(), LINK);
}

fn release(c: &mut Canvas, cx: &mut Cx) {
    let Some(repo) = repo(cx) else { return hint(c, icon::STAR, "Release", BAD_REPO, None) };
    let sample = r#"{"tag_name": "v0.92.1", "published_at": "2026-06-14T09:00:00Z"}"#;
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let data = ready!(c, icon::STAR, &repo, cx.json(&url, 3600, sample));
    let when = data["published_at"].as_str().and_then(DateTime::parse);
    let note = when.map_or(String::new(), |w| ago((cx.epoch_ms() - w.epoch_ms()) / 1000));
    stat(
        c,
        icon::STAR,
        repo.split('/').nth(1).unwrap_or(&repo),
        data["tag_name"].as_str().unwrap_or("—"),
        &note,
    );
    cx.mem.of::<Links>().urls = vec![format!("https://github.com/{repo}/releases/latest")];
    c.hit(c.bounds(), LINK);
}

// --- Money ---

const COINS: [(&str, &str); 8] = [
    ("Bitcoin", "BTC"),
    ("Ethereum", "ETH"),
    ("Solana", "SOL"),
    ("Ripple", "XRP"),
    ("Cardano", "ADA"),
    ("Dogecoin", "DOGE"),
    ("Litecoin", "LTC"),
    ("Polkadot", "DOT"),
];
const PRICE_SAMPLE: &str = r#"{"bitcoin": {"usd": 104250, "usd_24h_change": 1.8}, "ethereum": {"usd": 3920, "usd_24h_change": -0.6},
    "solana": {"usd": 182.4, "usd_24h_change": 3.1}, "ripple": {"usd": 2.18, "usd_24h_change": 0.4},
    "cardano": {"usd": 0.83, "usd_24h_change": -1.2}, "dogecoin": {"usd": 0.21, "usd_24h_change": 5.7},
    "litecoin": {"usd": 96.2, "usd_24h_change": -0.2}, "polkadot": {"usd": 5.42, "usd_24h_change": 0.9}}"#;

fn price(v: f64, code: &str) -> String {
    let sign = match code {
        "USD" => "$",
        "GBP" => "£",
        "EUR" => "€",
        "JPY" => "¥",
        "AUD" => "A$",
        "CAD" => "C$",
        _ => "",
    };
    if v >= 1000.0 {
        let whole = format!("{v:.0}");
        let grouped: Vec<_> = whole.as_bytes().rchunks(3).rev().map(String::from_utf8_lossy).collect();
        return format!("{sign}{}", grouped.join(","));
    }
    if v >= 10.0 { format!("{sign}{v:.2}") } else { format!("{sign}{v:.4}") }
}

/// Every coin is requested together so all crypto widgets share one answer.
fn prices(cx: &mut Cx) -> (crate::jobs::Fetched, String) {
    let money = if cx.preview { "USD" } else { cx.opt("money") }.to_owned();
    let ids = COINS.map(|c| c.0.to_lowercase()).join(",");
    let url = format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={ids}&vs_currencies={}&include_24hr_change=true",
        money.to_lowercase()
    );
    (cx.json(&url, 300, PRICE_SAMPLE), money)
}

/// Price and percentage change of one coin.
fn quote(data: &Value, coin: &str, money: &str) -> (f64, f64) {
    let (coin, money) = (&data[coin.to_lowercase()], money.to_lowercase());
    (coin[&money].as_f64().unwrap_or(0.0), coin[format!("{money}_24h_change")].as_f64().unwrap_or(0.0))
}

fn crypto(c: &mut Canvas, cx: &mut Cx) {
    let coin = cx.opt("coin").to_owned();
    let (fetched, money) = prices(cx);
    let data = ready!(c, '\u{E825}', &coin, fetched);
    let (value, change) = quote(&data, &coin, &money);
    stat(c, '\u{E825}', &coin, &price(value, &money), &format!("{change:+.1}% today"));
}

fn crypto_list(c: &mut Canvas, cx: &mut Cx) {
    let (fetched, money) = prices(cx);
    let data = ready!(c, '\u{E825}', "Crypto", fetched);
    let r = header(c, '\u{E825}', "Crypto");
    let n = fit_rows(r, 26.0, COINS.len());
    for (i, (name, code)) in COINS.iter().take(n).enumerate() {
        let mut row = r.row(i, n, 0.0);
        let (value, change) = quote(&data, name, &money);
        let color = if change >= 0.0 { c.th.good } else { c.th.bad };
        c.text(&format!("{change:+.1}%"), row.cut_right(60.0), t(13.0).semibold().right().color(color));
        c.text(&price(value, &money), row.cut_right(96.0), t(13.0).right());
        c.text(code, row.cut_left(46.0), t(13.0).semibold());
        c.text(name, row, t(12.0).dim());
    }
}

fn currency(c: &mut Canvas, cx: &mut Cx) {
    let (from, to) = (cx.opt("from").to_owned(), cx.opt("to").to_owned());
    let amount = cx.opt_num("amount", 0.01, 1e9);
    let title = format!("{} {from}", crate::widgets::tools::number(amount));
    if from == to {
        return stat(c, '\u{E825}', &title, &price(amount, &to), "");
    }
    let url = format!("https://api.frankfurter.dev/v1/latest?base={}&symbols={}", encode(&from), encode(&to));
    let sample = r#"{"date": "2026-06-16", "rates": {"EUR": 1.1742}}"#;
    let data = ready!(c, '\u{E825}', &title, cx.json(&url, 6 * 3600, sample));
    let rate = data["rates"][&to].as_f64().unwrap_or(0.0);
    stat(
        c,
        '\u{E825}',
        &title,
        &price(rate * amount, &to),
        &format!("ECB rate, {}", data["date"].as_str().unwrap_or("")),
    );
}

// --- The world ---

fn site_status(c: &mut Canvas, cx: &mut Cx) {
    let Some(url) = address(cx.opt("url")) else {
        return hint(c, icon::GLOBE, "Site monitor", "Enter a website in Options, like example.com.", None);
    };
    let name = url.trim_start_matches("https://").trim_end_matches('/').to_owned();
    let wanted = url.clone();
    let check = move || Some(json!(http::status(&wanted)));
    let data = ready!(c, icon::GLOBE, &name, cx.job(&format!("status/{url}"), 120, "200", check));
    let (color, value, note) = match data.as_u64() {
        Some(s) if s < 400 => (c.th.good, "Up", format!("Answered {s}")),
        Some(s) => (c.th.warn, "Error", format!("Answered {s}")),
        None => (c.th.bad, "Down", "No answer".to_owned()),
    };
    stat(c, icon::GLOBE, &name, value, &note);
    // Strips have their note on the right, so the light moves to the middle.
    let at = match (c.w, c.h) {
        (w, h) if h < 100.0 && w > 200.0 => (w / 2.0, h / 2.0),
        (w, h) if h < 100.0 => (w - 20.0, h / 2.0),
        (w, h) => (w - 24.0, h / 2.0 - 4.0),
    };
    c.circle(at.0, at.1, 7.0, color);
}

fn earthquakes(c: &mut Canvas, cx: &mut Cx) {
    const SAMPLE: &str = r#"{"features": [{"properties": {"mag": 5.8, "place": "120 km E of Hachinohe, Japan", "time": 1781680000000}},
        {"properties": {"mag": 5.1, "place": "South Sandwich Islands region", "time": 1781660000000}},
        {"properties": {"mag": 4.9, "place": "64 km W of Ovalle, Chile", "time": 1781640000000}}]}"#;
    let url = "https://earthquake.usgs.gov/earthquakes/feed/v1.0/summary/4.5_day.geojson";
    let data = ready!(c, icon::GLOBE, "Earthquakes", cx.json(url, 900, SAMPLE));
    let list = data["features"].as_array().map_or(&[][..], Vec::as_slice);
    let r = header(c, icon::GLOBE, &format!("Earthquakes today · {}", list.len()));
    let n = fit_rows(r, 32.0, list.len());
    for (i, quake) in list.iter().take(n).enumerate() {
        let p = &quake["properties"];
        let mut row = r.row(i, n, 2.0);
        c.hit(row, LINK + i as u32);
        let size = p["mag"].as_f64().unwrap_or(0.0) as f32;
        let color = if size >= 6.0 { c.th.bad } else { c.th.warn };
        c.text(&format!("{size:.1}"), row.cut_left(40.0), t(17.0).semibold().color(color));
        let age = (cx.epoch_ms() - p["time"].as_i64().unwrap_or(0)) / 1000;
        c.text(&span(age), row.cut_right(60.0), t(11.0).dim().right());
        c.text(p["place"].as_str().unwrap_or("Unknown place"), row, t(13.0));
    }
    let links = list.iter().map(|q| q["properties"]["url"].as_str().unwrap_or("").to_owned());
    cx.mem.of::<Links>().urls = links.collect();
}

fn space_station(c: &mut Canvas, cx: &mut Cx) {
    let sample = r#"{"latitude": 31.4, "longitude": -42.8, "altitude": 421.3, "velocity": 27580}"#;
    let url = "https://api.wheretheiss.at/v1/satellites/25544";
    let data = ready!(c, icon::GLOBE, "Space station", cx.json(url, 15, sample));
    let get = |key: &str| data[key].as_f64().unwrap_or(0.0) as f32;
    let (lat, lon) = (get("latitude"), get("longitude"));
    let mut r = header(c, icon::GLOBE, "Space station");
    let foot = r.cut_bottom(18.0);
    let place = format!(
        "{:.1}°{} {:.1}°{}",
        lat.abs(),
        if lat < 0.0 { "S" } else { "N" },
        lon.abs(),
        if lon < 0.0 { "W" } else { "E" }
    );
    let text = if c.w > 200.0 { format!("{place} · {:.0} km up", get("altitude")) } else { place };
    c.text(&text, foot, t(12.0).dim().fit());
    r.cut_bottom(6.0);
    c.fill(r, 8.0, c.th.track.alpha(0.06));
    // A flat grid of the Earth: 30° squares with the equator marked.
    for i in 1..12 {
        let x = r.x + r.w * i as f32 / 12.0;
        c.line((x, r.y), (x, r.bottom()), c.th.track, 0.75);
    }
    for i in 1..6 {
        let y = r.y + r.h * i as f32 / 6.0;
        c.line((r.x, y), (r.right(), y), c.th.track.alpha(if i == 3 { 0.35 } else { 0.1 }), 0.75);
    }
    let (x, y) = (r.x + r.w * (lon + 180.0) / 360.0, r.y + r.h * (90.0 - lat) / 180.0);
    c.circle(x, y, 10.0, c.th.accent.alpha(0.3));
    c.circle(x, y, 5.0, c.th.accent);
}

fn launches(c: &mut Canvas, cx: &mut Cx) {
    const SAMPLE: &str = r#"{"results": [{"name": "Falcon 9 | Starlink Group", "net": "2026-06-17T18:40:00Z"},
        {"name": "Ariane 6 | Galileo L15", "net": "2026-06-20T11:05:00Z"},
        {"name": "Electron | Owl Watch", "net": "2026-06-23T03:30:00Z"}]}"#;
    // The free service allows 15 requests an hour, so ask rarely.
    let url =
        "https://ll.thespacedevs.com/2.2.0/launch/upcoming/?limit=8&mode=list&hide_recent_previous=true";
    let data = ready!(c, icon::STAR, "Launches", cx.json(url, 3600, SAMPLE));
    let r = header(c, icon::STAR, "Rocket launches");
    let list = data["results"].as_array().map_or(&[][..], Vec::as_slice);
    let n = fit_rows(r, 34.0, list.len());
    for (i, launch) in list.iter().take(n).enumerate() {
        let mut row = r.row(i, n, 2.0);
        row = row.center(row.w, row.h.min(36.0));
        let left =
            launch["net"].as_str().and_then(DateTime::parse).map(|t| (t.epoch_ms() - cx.epoch_ms()) / 1000);
        let text = match left {
            Some(s) if s > 0 => format!("in {}", span(s)),
            _ => "Now".into(),
        };
        c.text(&text, row.cut_right(76.0), t(12.0).semibold().right().accent());
        let name = launch["name"].as_str().unwrap_or("");
        let (rocket, mission) = name.split_once(" | ").unwrap_or((name, ""));
        c.text(mission, row.row(0, 2, 0.0), t(13.0).semibold());
        c.text(rocket, row.row(1, 2, 0.0), t(11.0).dim());
    }
}

fn joke(c: &mut Canvas, cx: &mut Cx) {
    let sample = r#"{"attachments": [{"text": "I only know 25 letters of the alphabet. I don’t know y."}]}"#;
    let data = ready!(c, '\u{E76E}', "Dad joke", cx.json("https://icanhazdadjoke.com/slack", 3600, sample));
    let r = header(c, '\u{E76E}', "Dad joke");
    c.text(data["attachments"][0]["text"].as_str().unwrap_or(""), r, t(17.0).wrap().fit());
    c.hit(c.bounds(), REFRESH);
}

fn joke_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        cx.act(|| crate::jobs::refresh("https://icanhazdadjoke.com/slack", std::time::Duration::ZERO));
        cx.flash("Here comes another…");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rss_and_atom() {
        let rss = "<rss><channel><title>Feed</title><item><title><![CDATA[A &amp; B]]></title>\
                   <link>https://x.test/?a=1&amp;b=2</link></item></channel></rss>";
        assert_eq!(
            parse_feed(rss).unwrap(),
            json!({"name": "Feed", "items": [["A & B", "https://x.test/?a=1&b=2"]]})
        );
        let atom = "<feed><title>F</title><entry><title type=\"html\">&lt;b&gt;Hi&lt;/b&gt; there</title>\
                    <link rel=\"alternate\" href=\"https://x.test/1\"/></entry></feed>";
        assert_eq!(parse_feed(atom).unwrap()["items"], json!([["Hi there", "https://x.test/1"]]));
        assert!(parse_feed("<html>not a feed</html>").is_none());
    }

    #[test]
    fn accepts_what_people_paste() {
        let full = |s: &str| Some(format!("https://{s}"));
        assert_eq!(address(" example.com "), full("example.com"));
        assert_eq!(address("http://example.com/rss?a=b"), full("example.com/rss?a=b"));
        assert_eq!(address("feed://example.com/x"), full("example.com/x"));
        for bad in ["", "hello", "two words.com", "https://", ".com", "x."] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn finds_the_feed_of_a_website() {
        let page = |href: &str| {
            format!(
                "<html><link rel=\"icon\" href=\"/i.png\"><link rel=\"alternate\" type=\"application/rss+xml\" href={href}></html>"
            )
        };
        let find = |href| feed_link(&page(href), "https://x.test/blog").unwrap();
        assert_eq!(find("\"/feed.xml?a=1&amp;b=2\""), "https://x.test/feed.xml?a=1&b=2");
        assert_eq!(find("'https://y.test/rss'"), "https://y.test/rss");
        assert_eq!(find("\"//y.test/rss\""), "https://y.test/rss");
        assert!(feed_link("<html></html>", "https://x.test").is_none());
    }

    /// Run with `cargo test -- --ignored`; needs the internet.
    #[test]
    #[ignore]
    fn suggested_feeds_work() {
        let site = ("discovery", "https://www.theverge.com");
        for (name, url) in FEEDS.iter().chain([&site]) {
            let feed = fetch_feed(url).unwrap_or_default();
            assert!(feed["items"].as_array().is_some_and(|i| i.len() > 2), "{name}: {feed:.200}");
        }
    }

    #[test]
    fn formats_prices() {
        assert_eq!(price(1_234_567.0, "USD"), "$1,234,567");
        assert_eq!(price(12.5, "GBP"), "£12.50");
        assert_eq!(price(0.1234, "EUR"), "€0.1234");
        assert_eq!(compact(98_400.0), "98k");
    }
}
