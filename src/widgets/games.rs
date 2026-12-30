//! Small games. Boards live in memory; best scores are saved.

use super::parts::{body, random};
use super::{Cx, Event, Key, Kind, Size::*};
use crate::canvas::{Canvas, t};
use crate::geom::Rect;
use crate::icon;
use crate::theme::Color;

const NEW: u32 = 1;
const FLAG: u32 = 2;
const PAD: u32 = 3;
const CELL: u32 = 100;

pub const KINDS: &[Kind] = &[
    Kind::new(
        "tic-tac-toe",
        "Noughts & crosses",
        "Play against the PC. It does not lose easily.",
        &[Small, Large],
        tic_tac_toe,
    )
    .on(tic_tac_toe_event),
    Kind::new(
        "minesweeper",
        "Minesweeper",
        "Clear the field. Use the flag to mark mines.",
        &[Large],
        minesweeper,
    )
    .on(minesweeper_event),
    Kind::new("2048", "2048", "Slide and merge with the arrow keys, or click a side.", &[Large], twenty48)
        .keys()
        .on(twenty48_event),
    Kind::new("snake", "Snake", "Steer with the arrow keys, or click where to turn.", &[Large], snake)
        .keys()
        .on(snake_event),
    Kind::new("fifteen", "Sliding puzzle", "Put the tiles back in order.", &[Large, Small], fifteen)
        .on(fifteen_event),
    Kind::new("pairs", "Pairs", "Find the matching cards.", &[Large, Wide], pairs).on(pairs_event),
    Kind::new(
        "lights-out",
        "Lights out",
        "Turn every light off; each press flips its neighbours.",
        &[Large, Small],
        lights,
    )
    .on(lights_event),
    Kind::new("simon", "Repeat after me", "Watch the colours, then copy them.", &[Small, Large], simon)
        .on(simon_event),
    Kind::new("reaction", "Reaction test", "Click as soon as it turns green.", &[Small, Wide], reaction)
        .on(reaction_event),
];

fn top_bar(c: &mut Canvas, r: &mut Rect, left: &str) {
    let mut bar = r.cut_top(26.0);
    r.cut_top(8.0);
    c.icon_button(bar.cut_right(26.0), icon::REFRESH, NEW);
    c.text(left, bar, t(14.0).semibold());
}

/// Saves a result if it beats the best. `lower` means smaller is better.
fn record(cx: &mut Cx, score: i64, lower: bool) {
    let best = cx.get("best").as_i64();
    if best.is_none_or(|b| if lower { score < b } else { score > b }) {
        cx.set("best", score);
    }
}

fn cell_of(event: &Event) -> Option<usize> {
    match event {
        Event::Click { id, .. } => id.checked_sub(CELL).map(|i| i as usize),
        _ => None,
    }
}

fn is_new(event: &Event) -> bool {
    matches!(event, Event::Click { id: NEW, .. })
}

// --- Noughts and crosses ---

/// 0 is empty, 1 the player, 2 the PC.
type Board = [u8; 9];

const LINES: [[usize; 3]; 8] =
    [[0, 1, 2], [3, 4, 5], [6, 7, 8], [0, 3, 6], [1, 4, 7], [2, 5, 8], [0, 4, 8], [2, 4, 6]];

fn winner(b: &Board) -> Option<[usize; 3]> {
    LINES.into_iter().find(|l| b[l[0]] != 0 && b[l[0]] == b[l[1]] && b[l[1]] == b[l[2]])
}

fn over(b: &Board) -> bool {
    winner(b).is_some() || !b.contains(&0)
}

/// How good the position is for the PC, looking all the way to the end.
fn outlook(b: &mut Board, turn: u8, depth: i32) -> i32 {
    if let Some(line) = winner(b) {
        return if b[line[0]] == 2 { 10 - depth } else { depth - 10 };
    }
    let free: Vec<usize> = (0..9).filter(|i| b[*i] == 0).collect();
    let scores = free.into_iter().map(|i| {
        b[i] = turn;
        let score = outlook(b, 3 - turn, depth + 1);
        b[i] = 0;
        score
    });
    if turn == 2 { scores.max() } else { scores.min() }.unwrap_or(0)
}

fn reply(b: &mut Board) {
    let free: Vec<usize> = (0..9).filter(|i| b[*i] == 0).collect();
    // One move in five is a guess, so that it can be beaten.
    let choice = if random(5) == 0 {
        free.get(random(free.len())).copied()
    } else {
        free.into_iter().max_by_key(|i| {
            let mut next = *b;
            next[*i] = 2;
            outlook(&mut next, 1, 0)
        })
    };
    if let Some(i) = choice {
        b[i] = 2;
    }
}

fn tic_tac_toe(c: &mut Canvas, cx: &mut Cx) {
    let b = *cx.mem.of::<Board>();
    let r = body(c).square();
    let line = winner(&b);
    for (i, mark) in b.iter().enumerate() {
        let cell = r.cell(i, 3, 3, 6.0);
        let won = line.is_some_and(|l| l.contains(&i));
        c.fill(cell, 8.0, if won { c.th.accent.alpha(0.35) } else { c.th.track });
        let m = cell.inset(cell.w * 0.27);
        let width = cell.w * 0.09;
        match mark {
            1 => {
                c.line((m.x, m.y), (m.right(), m.bottom()), c.th.accent, width);
                c.line((m.right(), m.y), (m.x, m.bottom()), c.th.accent, width);
            }
            2 => c.arc((m.cx(), m.cy()), m.w / 2.0, 0.0, 1.0, c.th.warn, width),
            _ => {}
        }
        c.hit(cell, CELL + i as u32);
    }
}

fn tic_tac_toe_event(cx: &mut Cx, event: Event) {
    let Some(i) = cell_of(&event) else { return };
    let b = cx.mem.of::<Board>();
    if over(b) {
        *b = Board::default();
    } else if b[i] == 0 {
        b[i] = 1;
        if !over(b) {
            reply(b);
        }
    }
}

// --- Minesweeper ---

const FIELD: usize = 9;
const MINES: usize = 10;

struct Mines {
    /// Laid after the first click so that it is always safe.
    mines: Vec<usize>,
    open: [bool; FIELD * FIELD],
    flags: [bool; FIELD * FIELD],
    flagging: bool,
    lost: bool,
}

impl Default for Mines {
    fn default() -> Self {
        let none = [false; FIELD * FIELD];
        Self { mines: Vec::new(), open: none, flags: none, flagging: false, lost: false }
    }
}

fn neighbours(i: usize, n: usize) -> impl Iterator<Item = usize> {
    let (x, y) = ((i % n) as i32, (i / n) as i32);
    (0..9)
        .filter(|k| *k != 4)
        .map(move |k| (x + k % 3 - 1, y + k / 3 - 1))
        .filter(move |(x, y)| (0..n as i32).contains(x) && (0..n as i32).contains(y))
        .map(move |(x, y)| y as usize * n + x as usize)
}

impl Mines {
    fn around(&self, i: usize) -> usize {
        neighbours(i, FIELD).filter(|n| self.mines.contains(n)).count()
    }

    fn won(&self) -> bool {
        !self.lost && self.open.iter().filter(|o| **o).count() == FIELD * FIELD - MINES
    }

    fn reveal(&mut self, start: usize) {
        if self.mines.is_empty() {
            while self.mines.len() < MINES {
                let i = random(FIELD * FIELD);
                if i != start && !self.mines.contains(&i) && !neighbours(start, FIELD).any(|n| n == i) {
                    self.mines.push(i);
                }
            }
        }
        if self.mines.contains(&start) {
            self.lost = true;
            return;
        }
        let mut queue = vec![start];
        while let Some(i) = queue.pop() {
            if !std::mem::replace(&mut self.open[i], true) && self.around(i) == 0 {
                queue.extend(neighbours(i, FIELD).filter(|n| !self.open[*n] && !self.flags[*n]));
            }
        }
    }
}

fn minesweeper(c: &mut Canvas, cx: &mut Cx) {
    let g = cx.mem.of::<Mines>();
    let left = MINES as i32 - g.flags.iter().filter(|f| **f).count() as i32;
    let status = if g.lost {
        "Boom! Try again".into()
    } else if g.won() {
        "Cleared!".into()
    } else {
        format!("{left} mines")
    };
    let mut r = body(c);
    let flag = Rect::new(r.right() - 62.0, r.y, 26.0, 26.0);
    top_bar(c, &mut r, &status);
    c.fill(flag, 13.0, if g.flagging { c.th.accent } else { c.th.track });
    c.icon('\u{E7C1}', flag, 12.0, if g.flagging { c.th.accent.ink() } else { c.th.text });
    c.hit(flag, FLAG);
    let r = r.square();
    let inks =
        [0x60a5fa, 0x4ade80, 0xf87171, 0xa78bfa, 0xfb923c, 0x2dd4bf, 0xf472b6, 0x94a3b8].map(Color::hex);
    for i in 0..FIELD * FIELD {
        let cell = r.cell(i, FIELD, FIELD, 2.0);
        let mine = g.mines.contains(&i);
        c.fill(cell, 4.0, if g.open[i] { c.th.track.alpha(0.04) } else { c.th.track.alpha(0.18) });
        if g.lost && mine {
            c.circle(cell.cx(), cell.cy(), cell.w * 0.26, c.th.bad);
        } else if g.open[i] {
            if let n @ 1.. = g.around(i) {
                c.text(&n.to_string(), cell, t(15.0).bold().center().color(inks[n - 1]));
            }
        } else if g.flags[i] {
            c.icon('\u{E7C1}', cell, 12.0, c.th.warn);
        }
        c.hit(cell, CELL + i as u32);
    }
}

fn minesweeper_event(cx: &mut Cx, event: Event) {
    let g = cx.mem.of::<Mines>();
    if is_new(&event) || ((g.lost || g.won()) && cell_of(&event).is_some()) {
        *g = Mines::default();
    } else if let Some(i) = cell_of(&event) {
        if g.flagging {
            g.flags[i] = !g.flags[i] && !g.open[i];
        } else if !g.flags[i] {
            g.reveal(i);
        }
    } else if let Event::Click { id: FLAG, .. } = event {
        g.flagging = !g.flagging;
    }
}

// --- 2048 ---

#[derive(Default)]
struct Tiles {
    cells: [u32; 16],
    score: i64,
}

impl Tiles {
    fn spawn(&mut self) {
        let free: Vec<usize> = (0..16).filter(|i| self.cells[*i] == 0).collect();
        if let Some(i) = free.get(random(free.len())) {
            self.cells[*i] = if random(10) == 0 { 4 } else { 2 };
        }
    }

    /// Slides everything towards side 0 left, 1 right, 2 up or 3 down.
    fn slide(&mut self, side: usize) {
        let before = self.cells;
        for line in 0..4 {
            let index = |k: usize| match side {
                0 => line * 4 + k,
                1 => line * 4 + 3 - k,
                2 => k * 4 + line,
                _ => (3 - k) * 4 + line,
            };
            let mut out: Vec<u32> = Vec::new();
            let mut merged = false;
            for v in (0..4).map(|k| self.cells[index(k)]).filter(|v| *v != 0) {
                if !merged && out.last() == Some(&v) {
                    *out.last_mut().unwrap() *= 2;
                    self.score += v as i64 * 2;
                    merged = true;
                } else {
                    out.push(v);
                    merged = false;
                }
            }
            out.resize(4, 0);
            (0..4).for_each(|k| self.cells[index(k)] = out[k]);
        }
        if self.cells != before {
            self.spawn();
        }
    }

    fn stuck(&self) -> bool {
        (0..4).all(|side| {
            let mut copy = Self { cells: self.cells, score: 0 };
            copy.slide(side);
            copy.cells == self.cells
        })
    }
}

fn twenty48(c: &mut Canvas, cx: &mut Cx) {
    let best = cx.int("best");
    let g = cx.mem.of::<Tiles>();
    if g.cells == [0; 16] {
        g.spawn();
        g.spawn();
    }
    let mut r = body(c);
    let status = if g.stuck() {
        "No moves left. Click to restart".into()
    } else {
        format!("{}   Best {}", g.score, best.max(g.score))
    };
    top_bar(c, &mut r, &status);
    let r = r.square();
    for (i, v) in g.cells.iter().enumerate() {
        let cell = r.cell(i, 4, 4, 6.0);
        if *v == 0 {
            c.fill(cell, 8.0, c.th.track.alpha(0.06));
            continue;
        }
        let paper = Color::hsl(48.0 - v.ilog2() as f32 * 14.0, 0.75, 0.62);
        c.fill(cell, 8.0, paper);
        c.text(&v.to_string(), cell.inset(4.0), t(24.0).bold().center().fit().color(paper.ink()));
    }
    c.hit(r, PAD);
}

/// The side of a square a click is nearest to: 0 left, 1 right, 2 up, 3 down.
fn side((x, y): (f32, f32)) -> usize {
    let (dx, dy) = (x - 0.5, y - 0.5);
    match dx.abs() > dy.abs() {
        true => (dx > 0.0) as usize,
        false => 2 + (dy > 0.0) as usize,
    }
}

/// The side an arrow key points to, numbered as in [`side`].
fn arrow(key: Key) -> Option<usize> {
    [Key::Left, Key::Right, Key::Up, Key::Down].iter().position(|k| *k == key)
}

fn twenty48_event(cx: &mut Cx, event: Event) {
    let g = cx.mem.of::<Tiles>();
    if is_new(&event) || (g.stuck() && matches!(event, Event::Click { .. } | Event::Key(Key::Enter))) {
        *g = Tiles::default();
        return;
    }
    let to = match event {
        Event::Click { id: PAD, at, .. } => side(at),
        Event::Key(key) => match arrow(key) {
            Some(side) => side,
            None => return,
        },
        _ => return,
    };
    if !g.stuck() {
        g.slide(to);
        let score = g.score;
        record(cx, score, false);
    }
}

// --- Snake ---

const PLOT: i32 = 14;

struct Snake {
    /// Head first.
    body: Vec<(i32, i32)>,
    direction: (i32, i32),
    food: (i32, i32),
    playing: bool,
    dead: bool,
    /// When the last step was taken.
    stepped: i64,
}

impl Default for Snake {
    fn default() -> Self {
        let body = vec![(6, 7), (5, 7), (4, 7)];
        Self { body, direction: (1, 0), food: (10, 4), playing: false, dead: false, stepped: 0 }
    }
}

impl Snake {
    fn step(&mut self) {
        let head = (self.body[0].0 + self.direction.0, self.body[0].1 + self.direction.1);
        let inside = (0..PLOT).contains(&head.0) && (0..PLOT).contains(&head.1);
        if !inside || self.body[..self.body.len() - 1].contains(&head) {
            self.playing = false;
            self.dead = true;
            return;
        }
        self.body.insert(0, head);
        if head == self.food {
            let free: Vec<_> =
                (0..PLOT * PLOT).map(|i| (i % PLOT, i / PLOT)).filter(|p| !self.body.contains(p)).collect();
            self.food = free.get(random(free.len())).copied().unwrap_or(head);
        } else {
            self.body.pop();
        }
    }
}

fn snake(c: &mut Canvas, cx: &mut Cx) {
    const STEP: i64 = 170;
    let (now, best) = (cx.epoch_ms(), cx.int("best"));
    let g = cx.mem.of::<Snake>();
    if g.playing && now - g.stepped >= STEP {
        g.step();
        g.stepped = now;
    }
    let (score, playing, dead) = (g.body.len() as i64 - 3, g.playing, g.dead);
    let mut r = body(c);
    top_bar(c, &mut r, &format!("{score}   Best {}", best.max(score)));
    let r = r.square();
    c.fill(r, 8.0, c.th.track.alpha(0.06));
    let g = cx.mem.of::<Snake>();
    let at = |p: (i32, i32)| r.cell((p.1 * PLOT + p.0) as usize, PLOT as usize, PLOT as usize, 1.5);
    c.fill(at(g.food), 9.0, c.th.bad);
    for (i, p) in g.body.iter().enumerate() {
        c.fill(at(*p), 5.0, c.th.accent.alpha(if i == 0 { 1.0 } else { 0.7 }));
    }
    c.hit(r, PAD);
    if playing {
        cx.wake_in(STEP as u32 / 2);
    } else {
        let text = if dead { "Game over. Click to play" } else { "Click to play" };
        c.text(text, r, t(16.0).semibold().center());
    }
    if dead {
        record(cx, score, false);
    }
}

fn snake_event(cx: &mut Cx, event: Event) {
    let g = cx.mem.of::<Snake>();
    if is_new(&event) {
        *g = Snake::default();
    }
    if let Event::Key(key) = event {
        let Some(side) = arrow(key) else { return };
        let to = [(-1, 0), (1, 0), (0, -1), (0, 1)][side];
        if !g.playing {
            *g = Snake { playing: true, ..Snake::default() };
        }
        // Compared with the last step, as two quick turns could otherwise fold it back on itself.
        if (g.body[0].0 + to.0, g.body[0].1 + to.1) != g.body[1] {
            g.direction = to;
        }
        return;
    }
    let Event::Click { id: PAD, at, .. } = event else { return };
    if !g.playing {
        *g = Snake { playing: true, ..Snake::default() };
        return;
    }
    // Turn towards the click, measured from the snake's head and across its path.
    let target =
        (at.0 * PLOT as f32 - g.body[0].0 as f32 - 0.5, at.1 * PLOT as f32 - g.body[0].1 as f32 - 0.5);
    let along = g.body[0].0 != g.body[1].0;
    g.direction = if along {
        (0, if target.1 > 0.0 { 1 } else { -1 })
    } else {
        (if target.0 > 0.0 { 1 } else { -1 }, 0)
    };
}

// --- Sliding puzzle ---

struct Fifteen {
    cells: [u8; 16],
    moves: i64,
}

impl Default for Fifteen {
    /// Shuffled with legal moves, so it can always be solved.
    fn default() -> Self {
        let mut g = Self { cells: std::array::from_fn(|i| (i as u8 + 1) % 16), moves: 0 };
        for _ in 0..400 {
            g.press(random(16));
        }
        g.moves = 0;
        g
    }
}

impl Fifteen {
    fn press(&mut self, i: usize) {
        let mut gap = self.cells.iter().position(|v| *v == 0).unwrap_or(0);
        // Every tile between the pressed one and the gap moves along.
        let step: isize = match (i % 4 == gap % 4, i / 4 == gap / 4) {
            (true, false) => 4,
            (false, true) => 1,
            _ => return,
        };
        let step = if i < gap { -step } else { step };
        while gap != i {
            let next = gap.saturating_add_signed(step);
            self.cells.swap(gap, next);
            gap = next;
            self.moves += 1;
        }
    }

    fn solved(&self) -> bool {
        self.cells.iter().enumerate().all(|(i, v)| *v as usize == (i + 1) % 16)
    }
}

fn fifteen(c: &mut Canvas, cx: &mut Cx) {
    let g = cx.mem.of::<Fifteen>();
    let mut r = body(c);
    if c.h > 200.0 {
        let status =
            if g.solved() { format!("Solved in {}!", g.moves) } else { format!("{} moves", g.moves) };
        top_bar(c, &mut r, &status);
    }
    let r = r.square();
    for (i, v) in g.cells.iter().enumerate().filter(|(_, v)| **v != 0) {
        let cell = r.cell(i, 4, 4, 4.0);
        let home = *v as usize == i + 1;
        c.fill(cell, 7.0, if home { c.th.accent.alpha(0.45) } else { c.th.track });
        c.text(&v.to_string(), cell, t(cell.h * 0.42).semibold().center());
        c.hit(cell, CELL + i as u32);
    }
}

fn fifteen_event(cx: &mut Cx, event: Event) {
    let g = cx.mem.of::<Fifteen>();
    if is_new(&event) || (g.solved() && cell_of(&event).is_some()) {
        *g = Fifteen::default();
    } else if let Some(i) = cell_of(&event) {
        g.press(i);
    }
}

// --- Pairs ---

struct Pairs {
    cards: Vec<usize>,
    found: Vec<usize>,
    /// Face up right now, at most two.
    up: Vec<usize>,
    turns: i64,
}

impl Default for Pairs {
    fn default() -> Self {
        let mut cards: Vec<usize> = (0..16).map(|i| i / 2).collect();
        for i in (1..cards.len()).rev() {
            cards.swap(i, random(i + 1));
        }
        Self { cards, found: Vec::new(), up: Vec::new(), turns: 0 }
    }
}

fn pairs(c: &mut Canvas, cx: &mut Cx) {
    const FACES: [&str; 8] = ["🍎", "🚗", "🐸", "🎈", "🌵", "⚽", "🎸", "🦊"];
    let g = cx.mem.of::<Pairs>();
    let mut r = body(c);
    let (cols, rows) = if c.h > 200.0 { (4, 4) } else { (8, 2) };
    let done = g.found.len() == g.cards.len();
    let status = if done { format!("Done in {} turns!", g.turns) } else { format!("{} turns", g.turns) };
    top_bar(c, &mut r, &status);
    for (i, card) in g.cards.iter().enumerate() {
        let cell = r.cell(i, cols, rows, 6.0);
        let found = g.found.contains(&i);
        if found || g.up.contains(&i) {
            c.fill(cell, 8.0, c.th.accent.alpha(if found { 0.15 } else { 0.4 }));
            c.text(FACES[*card], cell, t(cell.w.min(cell.h) * 0.55).center());
        } else {
            c.fill(cell, 8.0, c.th.track);
        }
        c.hit(cell, CELL + i as u32);
    }
}

fn pairs_event(cx: &mut Cx, event: Event) {
    let g = cx.mem.of::<Pairs>();
    if is_new(&event) {
        *g = Pairs::default();
    }
    let Some(i) = cell_of(&event) else { return };
    if g.up.len() == 2 {
        g.up.clear();
    }
    if g.found.contains(&i) || g.up.contains(&i) {
        return;
    }
    g.up.push(i);
    if let [a, b] = g.up[..] {
        g.turns += 1;
        if g.cards[a] == g.cards[b] {
            g.found.append(&mut g.up);
        }
    }
}

// --- Lights out ---

struct Lights {
    on: [bool; 25],
    presses: i64,
}

impl Default for Lights {
    /// Made by pressing a solved board, so it can always be solved.
    fn default() -> Self {
        let mut g = Self { on: [false; 25], presses: 0 };
        while !g.on.contains(&true) {
            (0..12).for_each(|_| g.press(random(25)));
        }
        g.presses = 0;
        g
    }
}

impl Lights {
    fn press(&mut self, i: usize) {
        for (j, on) in self.on.iter_mut().enumerate() {
            *on ^= (i % 5).abs_diff(j % 5) + (i / 5).abs_diff(j / 5) <= 1;
        }
        self.presses += 1;
    }
}

fn lights(c: &mut Canvas, cx: &mut Cx) {
    let g = cx.mem.of::<Lights>();
    let mut r = body(c);
    if c.h > 200.0 {
        let out = !g.on.contains(&true);
        let status = if out { format!("Dark in {}!", g.presses) } else { format!("{} presses", g.presses) };
        top_bar(c, &mut r, &status);
    }
    let r = r.square();
    for (i, on) in g.on.iter().enumerate() {
        let cell = r.cell(i, 5, 5, 5.0);
        c.fill(cell, 7.0, if *on { Color::hex(0xfacc15) } else { c.th.track });
        c.hit(cell, CELL + i as u32);
    }
}

fn lights_event(cx: &mut Cx, event: Event) {
    let g = cx.mem.of::<Lights>();
    if is_new(&event) || (!g.on.contains(&true) && cell_of(&event).is_some()) {
        *g = Lights::default();
    } else if let Some(i) = cell_of(&event) {
        g.press(i);
    }
}

// --- Repeat after me ---

#[derive(Default)]
struct Simon {
    pattern: Vec<usize>,
    /// How many the player has repeated so far.
    done: usize,
    /// When the pattern started playing.
    shown_at: i64,
    lost: bool,
    /// The pad last pressed, lit until a moment.
    pressed: Option<(usize, i64)>,
}

const FLASH: i64 = 550;

fn simon(c: &mut Canvas, cx: &mut Cx) {
    let now = cx.epoch_ms();
    let best = cx.int("best");
    let g = cx.mem.of::<Simon>();
    let step = (now - g.shown_at) / FLASH;
    let showing = !g.pattern.is_empty() && step <= g.pattern.len() as i64;
    // The end of each flash is dark, so that repeats can be told apart.
    let lit = (showing && step >= 1 && (now - g.shown_at) % FLASH < FLASH * 3 / 4)
        .then(|| g.pattern.get(step as usize - 1).copied())
        .flatten()
        .or(g.pressed.filter(|p| now < p.1).map(|p| p.0));
    let wait = if showing || lit.is_some() { Some(60) } else { None };
    let r = body(c).square();
    for (i, color) in [0x4ade80, 0xf87171, 0xfacc15, 0x60a5fa].into_iter().enumerate() {
        let cell = r.cell(i, 2, 2, 8.0);
        c.fill(cell, 14.0, Color::hex(color).alpha(if lit == Some(i) { 1.0 } else { 0.35 }));
        c.hit(cell, CELL + i as u32);
    }
    let hub = r.center(r.w * 0.42, r.w * 0.42);
    c.circle(hub.cx(), hub.cy(), hub.w / 2.0, c.th.background.alpha(1.0));
    let text = match g.pattern.len() {
        0 if g.lost => format!("Best {best}"),
        0 => "Play".into(),
        n => (n - 1).to_string(),
    };
    c.text(&text, hub.inset(6.0), t(hub.w * 0.3).semibold().center().fit());
    c.hit(hub, NEW);
    if let Some(ms) = wait {
        cx.wake_in(ms);
    }
}

fn simon_event(cx: &mut Cx, event: Event) {
    let now = cx.epoch_ms();
    let g = cx.mem.of::<Simon>();
    if is_new(&event) || (g.pattern.is_empty() && cell_of(&event).is_some()) {
        *g = Simon { pattern: vec![random(4)], shown_at: now, ..Default::default() };
        return;
    }
    let Some(i) = cell_of(&event) else { return };
    if (now - g.shown_at) / FLASH <= g.pattern.len() as i64 {
        return;
    }
    g.pressed = Some((i, now + 200));
    if g.pattern[g.done] != i {
        let score = g.pattern.len() as i64 - 1;
        *g = Simon { lost: true, ..Default::default() };
        return record(cx, score, false);
    }
    g.done += 1;
    if g.done == g.pattern.len() {
        g.pattern.push(random(4));
        g.done = 0;
        g.shown_at = now + 400;
    }
}

// --- Reaction test ---

#[derive(Default)]
enum Reaction {
    #[default]
    Idle,
    /// Turns green at this time.
    Waiting(i64),
    Early,
    Result(i64),
}

fn reaction(c: &mut Canvas, cx: &mut Cx) {
    let now = cx.epoch_ms();
    let best = cx.get("best").as_i64();
    let (paper, title, note) = match *cx.mem.of::<Reaction>() {
        Reaction::Idle => {
            (c.th.track, "Click to start".into(), best.map_or(String::new(), |b| format!("Best {b} ms")))
        }
        Reaction::Waiting(at) if now < at => {
            (c.th.bad.alpha(0.7), "Wait…".into(), "Click when it turns green".into())
        }
        Reaction::Waiting(_) => (Color::hex(0x22c55e), "Click!".into(), String::new()),
        Reaction::Early => (c.th.track, "Too soon".into(), "Click to try again".into()),
        Reaction::Result(ms) => (c.th.track, format!("{ms} ms"), format!("Best {} ms", best.unwrap_or(ms))),
    };
    if let Reaction::Waiting(at) = *cx.mem.of::<Reaction>()
        && now < at
    {
        cx.wake_in((at - now) as u32);
    }
    let r = c.bounds().inset(8.0);
    c.fill(r, 10.0, paper);
    let text = r.center(r.w - 12.0, 60.0);
    c.text(&title, text.row(0, 2, 0.0), t(22.0).semibold().center().fit());
    c.text(&note, text.row(1, 2, 0.0), t(12.0).center().fit());
    c.hit(r, PAD);
}

fn reaction_event(cx: &mut Cx, event: Event) {
    let Event::Click { .. } = event else { return };
    let now = cx.epoch_ms();
    let state = cx.mem.of::<Reaction>();
    match *state {
        Reaction::Waiting(at) if now < at => *state = Reaction::Early,
        Reaction::Waiting(at) => {
            *state = Reaction::Result(now - at);
            record(cx, now - at, true);
        }
        _ => *state = Reaction::Waiting(now + 1500 + random(3000) as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_merge_once_per_move() {
        let mut g = Tiles::default();
        g.cells[..4].copy_from_slice(&[2, 2, 4, 4]);
        g.slide(0);
        assert_eq!(g.cells[..2], [4, 8]);
        assert_eq!(g.score, 12);
        let mut g = Tiles::default();
        g.cells[..4].copy_from_slice(&[2, 2, 2, 0]);
        g.slide(1);
        assert_eq!(g.cells[2..4], [2, 4]);
    }

    #[test]
    fn pc_blocks_a_win() {
        let mut b: Board = [1, 1, 0, 0, 2, 0, 0, 0, 0];
        let best = (0..9).filter(|i| b[*i] == 0).max_by_key(|i| {
            let mut next = b;
            next[*i] = 2;
            outlook(&mut next, 1, 0)
        });
        assert_eq!(best, Some(2));
        reply(&mut b);
        assert_eq!(b.iter().filter(|v| **v == 2).count(), 2);
    }

    #[test]
    fn first_reveal_is_safe() {
        for start in 0..FIELD * FIELD {
            let mut g = Mines::default();
            g.reveal(start);
            assert!(!g.lost && g.open[start]);
        }
    }
}
