//! Lists, notes and trackers. Everything typed here stays in the local config file.

use serde_json::{Map, Value, json};

use super::parts::{self, body, checkbox, header, items, list, list_event, random};
use super::{Cx, Event, Every::*, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::options::{choice, text};
use crate::theme::Color;

const EDIT: u32 = 1;
const MORE: u32 = 2;
const LESS: u32 = 3;
const ROW: u32 = 100;
const NAME: u32 = 200;

pub const KINDS: &[Kind] = &[
    Kind::new("todo", "To-do list", "Tick things off. Click a line to edit it.", &[Wide, Large, Tall], todo)
        .opts(&[text("title", "Title", "To do")])
        .sample(
            r#"{"items": [{"text": "Send invoice", "done": true}, {"text": "Book train tickets"},
                {"text": "Call the plumber"}, {"text": "Water the plants"}]}"#,
        )
        .on(list_event),
    Kind::new("note", "Sticky note", "A coloured note. Click to write.", &[Small, Wide, Tall, Large], note)
        .opts(&[choice("color", "Paper", &["Yellow", "Pink", "Green", "Blue", "Purple", "Card"])])
        .sample(r#"{"text": "Wifi for guests is on the fridge.\n\nBin day: Thursday"}"#)
        .on(text_event),
    Kind::new("focus", "Today’s focus", "The one thing that matters today.", &[Wide, Strip, Small], focus)
        .every(Minute)
        .sample(r#"{"text": "Finish the first draft", "day": 20621}"#)
        .on(focus_event),
    Kind::new("top-three", "Top three", "Three priorities, fresh every morning.", &[Wide, Small], top_three)
        .every(Minute)
        .sample(r#"{"day": 20621, "rows": ["Design review", "Reply to Ana", "Gym"], "done": [true, false, false]}"#)
        .on(top_three_event),
    Kind::new("routine", "Daily checklist", "A list that unticks itself overnight.", &[Wide, Large, Tall], routine)
        .every(Minute)
        .sample(
            r#"{"day": 20621, "items": [{"text": "Stretch", "done": true}, {"text": "Vitamins", "done": true},
                {"text": "Read 10 pages"}, {"text": "Tidy desk"}]}"#,
        )
        .on(list_event),
    Kind::new("shopping", "Shopping list", "Tick things off as you go round the shop.", &[Wide, Large, Tall], shopping)
        .sample(
            r#"{"items": [{"text": "Oat milk"}, {"text": "Bread", "done": true}, {"text": "Tomatoes"},
                {"text": "Coffee beans"}]}"#,
        )
        .on(list_event),
    Kind::new("reading", "Reading list", "Books and articles to get to.", &[Wide, Large, Tall], reading)
        .sample(
            r#"{"items": [{"text": "Piranesi", "done": true}, {"text": "The Dispossessed"},
                {"text": "Thinking in Systems"}]}"#,
        )
        .on(list_event),
    Kind::new("habits", "Habit tracker", "Fill in a square for each day you keep it up.", &[Wide, Large], habits)
        .every(Minute)
        .sample(
            r#"{"rows": ["Run", "Read", "No sugar"], "marks": {"0": [20615, 20616, 20618, 20620, 20621],
                "1": [20615, 20616, 20617, 20618, 20619, 20620, 20621], "2": [20617, 20619, 20620]}}"#,
        )
        .on(habits_event),
    Kind::new("counter", "Counter", "Count anything with a click or the wheel.", &[Small, Strip, Mini], counter)
        .opts(&[text("name", "What you are counting", "Counter")])
        .sample(r#"{"count": 42}"#)
        .on(counter_event),
    Kind::new("water", "Water tracker", "Glasses drunk today.", &[Small, Wide], water)
        .every(Minute)
        .opts(&[text("goal", "Glasses a day", "8")])
        .sample(r#"{"day": 20621, "count": 5}"#)
        .on(water_event),
    Kind::new("goals", "Goal bars", "Progress on up to four goals; drag to update.", &[Wide, Large], goals)
        .sample(r#"{"rows": ["Learn Spanish", "Marathon", "Kitchen"], "values": [0.62, 0.35, 0.9]}"#)
        .on(goals_event),
    Kind::new("savings", "Savings goal", "How close you are to a target.", &[Small, Wide, Strip], savings)
        .opts(&[
            text("name", "Saving for", "Holiday"),
            text("target", "Target", "1500"),
            text("unit", "Currency", "£"),
            text("step", "Each click adds", "10"),
        ])
        .sample(r#"{"count": 960}"#)
        .on(savings_event),
    Kind::new("matrix", "Priority matrix", "Sort tasks by urgent and important.", &[Large, Wide], matrix)
        .sample(r#"{"cells": ["Tax return\nFix login bug", "Plan Q3\nExercise", "Expense form", "Old newsletters"]}"#)
        .on(cells_event),
    Kind::new("kanban", "Mini board", "To do, doing and done columns.", &[Wide, Large], kanban)
        .sample(r#"{"cells": ["Logo\nPricing page", "Homepage", "Domain\nCopy"]}"#)
        .on(cells_event),
    Kind::new("mood", "Mood log", "Pick a face each day and see the week.", &[Wide], mood)
        .every(Minute)
        .sample(r#"{"marks": {"20615": 3, "20616": 4, "20617": 2, "20618": 3, "20619": 4, "20621": 3}}"#)
        .on(mood_event),
    Kind::new("quote", "Daily quote", "A new thought each day; click for another.", &[Wide, Large], quote)
        .every(Minute)
        .on(quote_event),
];

fn todo(c: &mut Canvas, cx: &mut Cx) {
    let title = cx.opt("title").to_owned();
    let all = items(cx);
    let left = all.iter().filter(|i| !parts::is_done(i)).count();
    let r = header(c, icon::LIST, &if all.is_empty() { title } else { format!("{title} · {left} left") });
    list(c, cx, r, "Add a task");
}

fn reading(c: &mut Canvas, cx: &mut Cx) {
    let r = header(c, '\u{E82D}', "Reading list");
    list(c, cx, r, "Add something to read");
}

/// Clears the given keys when a new day starts.
fn new_day(cx: &mut Cx, reset: impl FnOnce(&mut Cx)) {
    let today = cx.now.date.days();
    if cx.int("day") != today && !cx.preview {
        reset(cx);
        cx.set("day", today);
    }
}

fn routine(c: &mut Canvas, cx: &mut Cx) {
    new_day(cx, |cx| {
        let mut list = items(cx);
        list.iter_mut().for_each(|i| i["done"] = json!(false));
        cx.set("items", list);
    });
    let all = items(cx);
    let done = all.iter().filter(|i| parts::is_done(i)).count();
    let r = header(c, icon::CHECK, &format!("Today · {done} of {}", all.len()));
    list(c, cx, r, "Add a daily step");
}

fn shopping(c: &mut Canvas, cx: &mut Cx) {
    let r = header(c, '\u{E7BF}', "Shopping");
    list(c, cx, r, "Add an item");
}

fn note(c: &mut Canvas, cx: &mut Cx) {
    let paper = match cx.opt("color") {
        "Yellow" => 0xfde68a,
        "Pink" => 0xfbcfe8,
        "Green" => 0xbbf7d0,
        "Blue" => 0xbfdbfe,
        "Purple" => 0xddd6fe,
        _ => 0,
    };
    let mut ink = c.th.text;
    if paper != 0 {
        c.fill(c.bounds(), 16.0, Color::hex(paper));
        ink = Color::hex(0x292524);
    }
    let r = body(c);
    match cx.str("text") {
        "" => c.text("Click to write…", r, t(14.0).top().color(ink.alpha(0.6))),
        text => c.text(text, r, t(14.0).wrap().top().color(ink)),
    }
    c.hit(c.bounds(), EDIT);
}

fn text_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: EDIT, rect, .. } => {
            cx.edit_lines(EDIT, rect.inset(8.0), cx.str("text").to_owned());
        }
        Event::Text { id: EDIT, text, .. } => cx.set("text", text),
        _ => {}
    }
}

fn focus(c: &mut Canvas, cx: &mut Cx) {
    new_day(cx, |cx| {
        cx.set("text", "");
        cx.set("done", false);
    });
    let done = cx.get("done") == true;
    let mut r = body(c);
    c.text("Today’s focus", r.cut_top(18.0), t(12.0).semibold().accent());
    let mark = r.cut_left(26.0);
    checkbox(c, mark, done);
    let text = cx.str("text").to_owned();
    let style = t(if c.h > 100.0 { 22.0 } else { 17.0 }).semibold().wrap().fit();
    if text.is_empty() {
        c.text("What matters most today?", r, style.dim());
    } else {
        c.text(&text, r, if done { style.dim().strike(true) } else { style });
    }
    c.hit(r, EDIT);
    c.hit(mark, MORE);
}

fn focus_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id: EDIT, rect, .. } => {
            cx.edit(EDIT, rect.center(rect.w, 34.0), cx.str("text").to_owned())
        }
        Event::Click { id: MORE, .. } => {
            let done = cx.get("done") == true;
            cx.set("done", !done);
        }
        Event::Text { id: EDIT, text, .. } => cx.set("text", text.trim()),
        _ => {}
    }
}

/// A saved list of short texts, padded to `n`.
fn rows(cx: &Cx, key: &str, n: usize) -> Vec<String> {
    let mut rows: Vec<String> =
        cx.get(key).as_array().into_iter().flatten().map(|v| v.as_str().unwrap_or("").to_owned()).collect();
    rows.resize(n, String::new());
    rows
}

fn top_three(c: &mut Canvas, cx: &mut Cx) {
    new_day(cx, |cx| {
        cx.set("rows", json!([]));
        cx.set("done", json!([]));
    });
    let r = header(c, icon::STAR, "Top three");
    for (i, text) in rows(cx, "rows", 3).iter().enumerate() {
        let mut row = r.row(i, 3, 4.0);
        let done = cx.get("done")[i] == true;
        let mark = row.cut_left(26.0);
        checkbox(c, mark, done);
        c.hit(mark, ROW + i as u32);
        let style = t(15.0);
        match text.as_str() {
            "" => c.text(&format!("Priority {}", i + 1), row, style.dim()),
            text if done => c.text(text, row, style.dim().strike(true)),
            text => c.text(text, row, style),
        }
        c.hit(row, NAME + i as u32);
    }
}

/// Handles editing of one text in the list saved under `key`. Returns true if it did.
fn edit_row(cx: &mut Cx, event: &Event, key: &str, n: usize) -> bool {
    let index = |id: u32| id.checked_sub(NAME).map(|i| i as usize).filter(|i| *i < n);
    match *event {
        Event::Click { id, rect, .. } => {
            let Some(i) = index(id) else { return false };
            cx.edit(id, rect, rows(cx, key, n)[i].clone());
        }
        Event::Text { id, text, .. } => {
            let Some(i) = index(id) else { return false };
            let mut list = rows(cx, key, n);
            list[i] = text.trim().to_owned();
            cx.set(key, list);
        }
        _ => return false,
    }
    true
}

fn top_three_event(cx: &mut Cx, event: Event) {
    if edit_row(cx, &event, "rows", 3) {
        return;
    }
    if let Event::Click { id, .. } = event {
        let mut done: Vec<bool> = (0..3).map(|i| cx.get("done")[i] == true).collect();
        if let Some(d) = done.get_mut(id.wrapping_sub(ROW) as usize) {
            *d = !*d;
            cx.set("done", done);
        }
    }
}

const HABITS: usize = 6;
const HABIT_DAYS: usize = 7;

fn marked(cx: &Cx, habit: usize, day: i64) -> bool {
    cx.get("marks")[habit.to_string()].as_array().is_some_and(|m| m.iter().any(|d| d.as_i64() == Some(day)))
}

fn habits(c: &mut Canvas, cx: &mut Cx) {
    let r = header(c, icon::CHECK, "Habits");
    let n = if c.h > 200.0 { HABITS } else { 3 };
    let today = cx.now.date.days();
    for (i, name) in rows(cx, "rows", HABITS).iter().take(n).enumerate() {
        let mut row = r.row(i, n, 4.0);
        let days = row.cut_right(HABIT_DAYS as f32 * 25.0);
        let empty = name.is_empty();
        c.text(if empty { "Add a habit" } else { name }, row, if empty { t(13.0).dim() } else { t(13.0) });
        c.hit(row, NAME + i as u32);
        if empty {
            continue;
        }
        for d in 0..HABIT_DAYS {
            let cell = days.col(d, HABIT_DAYS, 0.0);
            let day = today - (HABIT_DAYS - 1 - d) as i64;
            let on = marked(cx, i, day);
            c.fill(cell.center(20.0, 20.0), 6.0, if on { c.th.accent } else { c.th.track });
            if day == today && !on {
                c.stroke(cell.center(20.0, 20.0), 6.0, c.th.accent, 1.5);
            }
            c.hit(cell, ROW + (i * HABIT_DAYS + d) as u32);
        }
    }
}

fn habits_event(cx: &mut Cx, event: Event) {
    if edit_row(cx, &event, "rows", HABITS) {
        return;
    }
    let Event::Click { id, .. } = event else { return };
    let Some(cell) = id.checked_sub(ROW).map(|i| i as usize) else { return };
    let (habit, column) = (cell / HABIT_DAYS, cell % HABIT_DAYS);
    let day = cx.now.date.days() - (HABIT_DAYS - 1 - column) as i64;
    let mut marks = cx.get("marks").as_object().cloned().unwrap_or_default();
    let mut days = marks.get(&habit.to_string()).and_then(Value::as_array).cloned().unwrap_or_default();
    if marked(cx, habit, day) {
        days.retain(|d| d.as_i64() != Some(day));
    } else {
        days.push(json!(day));
    }
    marks.insert(habit.to_string(), json!(days));
    cx.set("marks", marks);
}

fn counter(c: &mut Canvas, cx: &mut Cx) {
    let name = cx.opt("name").to_owned();
    let count = cx.int("count").to_string();
    let mut r = body(c);
    if c.h < 100.0 {
        let plus = r.cut_right(34.0);
        c.icon_button(plus, icon::ADD, MORE);
        r.cut_right(6.0);
        let minus = r.cut_right(34.0);
        c.icon_button(minus, icon::MINUS, LESS);
        c.text(&name, r.cut_top(16.0), t(11.0).semibold().dim());
        return c.text(&count, r, t(26.0).semibold().fit());
    }
    c.text(&name, r.cut_top(18.0), t(12.0).semibold().dim().center());
    let row = r.cut_bottom(36.0);
    c.icon_button(row.col(0, 2, 8.0), icon::MINUS, LESS);
    c.icon_button(row.col(1, 2, 8.0), icon::ADD, MORE);
    c.text(&count, r, t(54.0).semibold().center().fit());
}

fn counter_event(cx: &mut Cx, event: Event) {
    let by = match event {
        Event::Click { id: MORE, .. } => 1,
        Event::Click { id: LESS, .. } => -1,
        Event::Scroll(n) => -n as i64,
        _ => return,
    };
    cx.set("count", cx.int("count") + by);
}

fn water_event(cx: &mut Cx, event: Event) {
    counter_event(cx, event);
    if cx.int("count") < 0 {
        cx.set("count", 0);
        cx.flash("Nothing to take away");
    }
}

fn water(c: &mut Canvas, cx: &mut Cx) {
    new_day(cx, |cx| cx.set("count", 0));
    let goal = cx.opt_num("goal", 1.0, 40.0) as i64;
    let count = cx.int("count").max(0);
    let blue = Color::hex(0x4aa8ff);
    // The card fills up as you drink.
    let level = (count as f32 / goal as f32).min(1.0);
    let all = c.bounds();
    c.clip(Rect { y: all.h * (1.0 - level), h: all.h * level, ..all }, |c| {
        c.fill(all, 16.0, blue.alpha(0.3))
    });
    let mut r = header(c, '\u{EB42}', "Water");
    let row = r.cut_bottom(36.0);
    c.icon_button(row.col(0, 2, 8.0), icon::MINUS, LESS);
    c.icon_button(row.col(1, 2, 8.0), icon::ADD, MORE);
    c.text(&format!("{count} / {goal}"), r, t(38.0).semibold().center().fit());
}

const GOALS: usize = 4;

fn goals(c: &mut Canvas, cx: &mut Cx) {
    let r = header(c, '\u{E7C1}', "Goals");
    for (i, name) in rows(cx, "rows", GOALS).iter().enumerate() {
        let mut row = r.row(i, GOALS, 2.0);
        let value = cx.get("values")[i].as_f64().unwrap_or(0.0) as f32;
        let label = row.cut_left(r.w * 0.4);
        c.text(
            if name.is_empty() { "Add a goal" } else { name },
            label,
            if name.is_empty() { t(13.0).dim() } else { t(13.0) },
        );
        c.hit(label, NAME + i as u32);
        if !name.is_empty() {
            c.text(&parts::percent(value), row.cut_right(40.0), t(12.0).dim().right());
            c.bar(row.center(row.w, 8.0), value, c.th.accent);
            c.hit_drag(row, ROW + i as u32);
        }
    }
}

fn goals_event(cx: &mut Cx, event: Event) {
    if edit_row(cx, &event, "rows", GOALS) {
        return;
    }
    if let Event::Click { id, at, .. } = event {
        let mut values: Vec<f64> = (0..GOALS).map(|i| cx.get("values")[i].as_f64().unwrap_or(0.0)).collect();
        if let Some(v) = values.get_mut(id.wrapping_sub(ROW) as usize) {
            *v = (at.0 as f64 * 100.0).round() / 100.0;
            cx.set("values", values);
        }
    }
}

fn savings(c: &mut Canvas, cx: &mut Cx) {
    let target = cx.opt_num("target", 1.0, 1e12);
    let saved = cx.num("count");
    let (name, unit) = (cx.opt("name").to_owned(), cx.opt("unit").to_owned());
    let note = format!("{unit}{saved:.0} of {unit}{target:.0}");
    let color = c.th.good;
    let fraction = (saved / target) as f32;
    let value = parts::percent(fraction);
    parts::gauge(
        c,
        parts::Gauge { glyph: '\u{E825}', title: &name, fraction, value: &value, note: &note, color },
    );
    c.hit(c.bounds(), MORE);
}

fn savings_event(cx: &mut Cx, event: Event) {
    let step = cx.opt_num("step", 0.01, 1e9);
    let by = match event {
        Event::Click { id: MORE, .. } => step,
        Event::Scroll(n) => -n as f64 * step,
        _ => return,
    };
    cx.set("count", (cx.num("count") + by).max(0.0));
}

/// A titled box of free text.
fn cell(c: &mut Canvas, cx: &Cx, r: Rect, index: usize, title: &str, color: Color) {
    c.fill(r, 10.0, color.alpha(0.16));
    let mut inner = r.pad(9.0, 6.0);
    c.text(title, inner.cut_top(17.0), t(11.0).semibold().color(color));
    c.text(&rows(cx, "cells", 4)[index], inner, t(12.0).wrap().top());
    c.hit(r, NAME + index as u32);
}

fn matrix(c: &mut Canvas, cx: &mut Cx) {
    let r = c.bounds().inset(10.0);
    let titles =
        [("Do now", c.th.bad), ("Schedule", c.th.accent), ("Delegate", c.th.warn), ("Drop", c.th.dim)];
    for (i, (title, color)) in titles.into_iter().enumerate() {
        cell(c, cx, r.cell(i, 2, 2, 6.0), i, title, color);
    }
}

fn kanban(c: &mut Canvas, cx: &mut Cx) {
    let r = c.bounds().inset(10.0);
    for (i, (title, color)) in
        [("To do", c.th.dim), ("Doing", c.th.accent), ("Done", c.th.good)].into_iter().enumerate()
    {
        cell(c, cx, r.col(i, 3, 6.0), i, title, color);
    }
}

fn cells_event(cx: &mut Cx, event: Event) {
    match event {
        Event::Click { id, rect, .. } => {
            let text = rows(cx, "cells", 4)[(id - NAME) as usize].clone();
            cx.edit_lines(id, Rect { y: rect.y + 20.0, h: rect.h - 24.0, ..rect }.pad(4.0, 0.0), text);
        }
        event @ Event::Text { .. } => {
            edit_row(cx, &event, "cells", 4);
        }
        _ => {}
    }
}

const FACES: [&str; 5] = ["😞", "😕", "😐", "🙂", "😄"];

fn mood(c: &mut Canvas, cx: &mut Cx) {
    let today = cx.now.date;
    let mark = |days: i64| cx.get("marks")[days.to_string()].as_u64().map(|m| m as usize % FACES.len());
    let mut r = header(c, '\u{EB52}', "How is today?");
    let faces = r.cut_top(44.0);
    for (i, face) in FACES.iter().enumerate() {
        let cell = faces.col(i, FACES.len(), 6.0);
        if mark(today.days()) == Some(i) {
            c.fill(cell, 10.0, c.th.accent.alpha(0.35));
        }
        c.text(face, cell, t(26.0).center());
        c.hit(cell, ROW + i as u32);
    }
    r.cut_top(6.0);
    for i in 0..7 {
        let day = today.plus(i - 6);
        let mut cell = r.col(i as usize, 7, 0.0);
        c.text(&day.weekday_name()[..1], cell.cut_bottom(15.0), t(10.0).dim().center());
        match mark(day.days()) {
            Some(m) => c.text(FACES[m], cell, t(17.0).center()),
            None => c.circle(cell.cx(), cell.cy(), 2.5, c.th.track),
        }
    }
}

fn mood_event(cx: &mut Cx, event: Event) {
    let Event::Click { id, .. } = event else { return };
    let mut marks: Map<String, Value> = cx.get("marks").as_object().cloned().unwrap_or_default();
    marks.insert(cx.now.date.days().to_string(), json!(id - ROW));
    cx.set("marks", marks);
}

/// All long out of copyright.
const QUOTES: &[(&str, &str)] = &[
    ("The obstacle on the path becomes the way.", "after Marcus Aurelius"),
    ("We suffer more often in imagination than in reality.", "Seneca"),
    ("Well begun is half done.", "Proverb"),
    ("Nothing great was ever achieved without enthusiasm.", "Ralph Waldo Emerson"),
    ("It is never too late to be what you might have been.", "attributed to George Eliot"),
    ("What we learn to do, we learn by doing.", "Aristotle"),
    ("A journey of a thousand miles begins with a single step.", "Lao Tzu"),
    ("No act of kindness, no matter how small, is ever wasted.", "Aesop"),
    ("He who has a why to live can bear almost any how.", "Friedrich Nietzsche"),
    ("Fortune favours the prepared mind.", "Louis Pasteur"),
    ("I have not failed. I’ve just found ten thousand ways that won’t work.", "attributed to Thomas Edison"),
    ("Simplicity is the ultimate sophistication.", "Proverb"),
    ("The best time to plant a tree was twenty years ago. The second best time is now.", "Proverb"),
    ("Not all those who hurry arrive.", "Proverb"),
    ("Little by little, one travels far.", "Proverb"),
    ("While there’s life, there’s hope.", "Cicero"),
    ("Begin at once to live, and count each separate day as a separate life.", "Seneca"),
    ("Very little is needed to make a happy life.", "Marcus Aurelius"),
    ("Do what you can, with what you have, where you are.", "Theodore Roosevelt"),
    ("If there is no struggle, there is no progress.", "Frederick Douglass"),
    ("I am not afraid of storms, for I am learning how to sail my ship.", "Louisa May Alcott"),
];

fn quote(c: &mut Canvas, cx: &mut Cx) {
    let index = (cx.now.date.days() + cx.int("skip")).rem_euclid(QUOTES.len() as i64) as usize;
    let (text, by) = QUOTES[index];
    let mut r = body(c).pad(4.0, 0.0);
    c.text(by, r.cut_bottom(20.0), t(12.0).dim());
    c.text(&format!("“{text}”"), r, t(if c.h > 200.0 { 28.0 } else { 19.0 }).semibold().wrap().fit());
    c.hit(c.bounds(), MORE);
}

fn quote_event(cx: &mut Cx, event: Event) {
    if let Event::Click { .. } = event {
        cx.set("skip", 1 + random(QUOTES.len() - 1) as i64 + cx.int("skip"));
    }
}
