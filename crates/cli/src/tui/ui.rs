//! Drawing: header with tabs and corpus stats, one screen per tab, a page viewer, footer with keys.
use super::app::{App, Mode, Tab, Viewer, TABS};
use ratatui::layout::{Alignment, Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Bar, BarChart, BarGroup, Block, BorderType, Cell, Clear, LineGauge, List, ListItem, ListState, Padding, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState, Table, TableState, Wrap,
};
use ratatui::Frame;
use crate::add as cli_add;
use runtime::answer::Verdict;
use std::time::Duration;

const ACCENT: Color = Color::Rgb(122, 162, 247);
const GREEN: Color = Color::Rgb(158, 206, 106);
const YELLOW: Color = Color::Rgb(224, 175, 104);
const RED: Color = Color::Rgb(247, 118, 142);
const PURPLE: Color = Color::Rgb(187, 154, 247);
const MUTED: Color = Color::Rgb(115, 122, 162);
const SEL_BG: Color = Color::Rgb(41, 46, 66);
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

fn panel(title: &str, focused: bool) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { ACCENT } else { MUTED }))
        .title(Line::from(format!(" {title} ")).bold().fg(if focused { ACCENT } else { Color::Reset }))
        .padding(Padding::horizontal(1))
}

fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for w in s.split_whitespace() {
        let cur = out.last_mut().unwrap();
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width.max(8) {
            out.push(w.to_string());
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
    }
    out
}

fn secs(d: Duration) -> String {
    format!("{:.1}s", d.as_secs_f32())
}

fn spinner(app: &App) -> &'static str {
    SPINNER[(app.started.elapsed().as_millis() / 80) as usize % SPINNER.len()]
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let [head, body, foot] = Layout::vertical([Constraint::Length(1), Constraint::Min(0), Constraint::Length(1)]).areas(f.area());
    header(f, head, app);
    match app.tab {
        Tab::Ask => ask(f, body, app),
        Tab::Summary => summary(f, body, app),
        Tab::Ledger => ledger(f, body, app),
        Tab::Conflicts => conflicts(f, body, app),
        Tab::Library => library(f, body, app),
        Tab::Eval => eval(f, body, app),
    }
    footer(f, foot, app);
    if app.help {
        help(f);
    }
    if let Some(p) = &app.prompt {
        add_prompt(f, app, p);
    }
}

fn add_prompt(f: &mut Frame, app: &App, value: &str) {
    let [a] = Layout::vertical([Constraint::Length(11)]).flex(Flex::Center).areas(f.area());
    let [a] = Layout::horizontal([Constraint::Max(90)]).flex(Flex::Center).areas(a);
    let w = a.width.saturating_sub(8) as usize;
    // Keep the end of a long path in view: that is where the typing happens.
    let shown: String = value.chars().skip(value.chars().count().saturating_sub(w)).collect();
    let lines = vec![
        Line::from(vec![Span::raw("› ").bold().fg(ACCENT), Span::raw(shown), Span::raw("▏").fg(ACCENT)]),
        Line::raw(""),
        Line::from(Span::raw("Drag a PDF or folder onto this window, paste a path, or type one (Tab completes).").fg(MUTED)),
        Line::from(Span::raw("Digital and scanned PDFs both work: pages without text are read with OCR.").fg(MUTED)),
        Line::from(Span::raw(format!("Copied into {}", app.workspace.join("corpus").display())).fg(MUTED)),
        Line::raw(""),
        Line::from(vec![Span::raw(" ⏎ ").bold().fg(ACCENT), Span::raw("add  ").fg(MUTED), Span::raw(" tab ").bold().fg(ACCENT), Span::raw("complete  ").fg(MUTED), Span::raw(" esc ").bold().fg(ACCENT), Span::raw("cancel").fg(MUTED)]),
    ];
    f.render_widget(Clear, a);
    f.render_widget(Paragraph::new(lines).block(panel("Add documents", true).padding(Padding::horizontal(2))), a);
}

/// The add job's stage checklist, shown at the top of Library while it runs (or failed).
fn add_job(f: &mut Frame, area: Rect, app: &App) {
    let Some(j) = &app.job else { return };
    let cur = cli_add::STAGES.iter().position(|(s, _)| *s == j.stage).unwrap_or(0);
    let mut lines: Vec<Line> = cli_add::STAGES
        .iter()
        .enumerate()
        .map(|(i, (_, name))| {
            let (mark, color) = match (i.cmp(&cur), &j.error) {
                (std::cmp::Ordering::Less, _) => ("✓", GREEN),
                (std::cmp::Ordering::Equal, Some(_)) => ("✗", RED),
                (std::cmp::Ordering::Equal, None) => (spinner(app), ACCENT),
                _ => ("·", MUTED),
            };
            let pct = match (i == cur, j.frac) {
                (true, Some(x)) if j.error.is_none() => format!("  {:.0}%", x * 100.0),
                _ => String::new(),
            };
            Line::from(vec![Span::raw(format!(" {mark} ")).fg(color).bold(), Span::raw(*name), Span::raw(pct).fg(MUTED)])
        })
        .collect();
    lines.push(match &j.error {
        Some(e) => Line::from(Span::raw(format!(" {e}  (esc to dismiss, a to retry)")).fg(RED)),
        None => Line::from(Span::raw(format!(" {} · {}", j.line, secs(j.started.elapsed()))).fg(MUTED)),
    });
    let title = if j.error.is_some() { "Adding documents failed" } else { "Adding documents" };
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(panel(title, true)), area);
}

fn header(f: &mut Frame, area: Rect, app: &App) {
    let s = &app.stats;
    let stats = Line::from(vec![
        Span::raw(format!("{} docs", s.docs)).fg(MUTED),
        Span::raw(" · ").fg(MUTED),
        Span::raw(format!("{} pages", thousands(s.pages as u64))).fg(MUTED),
        Span::raw(" · ").fg(MUTED),
        Span::raw(format!("{} facts", thousands(s.facts))).fg(MUTED),
        Span::raw(" · ").fg(MUTED),
        Span::raw(format!("⚠ {}", s.conflicts)).fg(RED),
        Span::raw(" · ").fg(MUTED),
        Span::raw(format!("LLM {:.0} tok/s ", app.ctx.cfg.decode_tok_s)).fg(GREEN),
    ]);
    let mut stats = stats;
    if let Some(j) = app.job.as_ref().filter(|j| j.error.is_none()) {
        // Takes the LLM speed's place so the header keeps its width.
        let step = cli_add::STAGES.iter().position(|(s, _)| *s == j.stage).unwrap_or(0) + 1;
        *stats.spans.last_mut().expect("stats") = Span::raw(format!("{} adding {step}/{} ", spinner(app), cli_add::STAGES.len())).fg(YELLOW);
    }
    let mut spans = vec![Span::raw(" ◆ VERITAS ").bold().fg(Color::Black).bg(ACCENT), Span::raw(" ")];
    for (i, (t, name)) in TABS.iter().enumerate() {
        let on = *t == app.tab;
        let label = format!(" {} {name} ", i + 1);
        spans.push(if on { Span::raw(label).bold().fg(ACCENT).bg(SEL_BG) } else { Span::raw(label).fg(MUTED) });
    }
    // Narrow terminal: drop stats from the left ("N docs", then pages…) rather than overprint the tabs.
    let tabs_w = Line::from(spans.clone()).width();
    while stats.width() + tabs_w > area.width as usize && stats.spans.len() > 2 {
        stats.spans.drain(..2);
    }
    let [left, right] = Layout::horizontal([Constraint::Min(0), Constraint::Length(stats.width() as u16)]).areas(area);
    f.render_widget(Line::from(spans), left);
    f.render_widget(stats, right);
}

fn footer(f: &mut Frame, area: Rect, app: &App) {
    let badge = match app.mode {
        Mode::Insert => Span::raw(" INSERT ").bold().fg(Color::Black).bg(GREEN),
        Mode::Normal => Span::raw(" NORMAL ").bold().fg(Color::Black).bg(ACCENT),
    };
    let keys: &[(&str, &str)] = match (app.mode, app.tab) {
        (Mode::Insert, Tab::Ask) => &[("⏎", "ask"), ("↑↓", "examples/history"), ("esc", "browse"), ("tab", "next tab")],
        (Mode::Insert, _) => &[("type", "filter"), ("↑↓", "select"), ("⏎/esc", "browse")],
        (Mode::Normal, Tab::Ask) => &[("j/k", "claim"), ("h/l", "citation"), ("o", "open PDF"), ("⏎", "new question"), ("+/-", "deadline"), ("?", "help"), ("q", "quit")],
        (Mode::Normal, Tab::Summary) => &[("j/k", "filing"), ("h/l", "point"), ("J/K", "scroll page"), ("o", "open PDF"), ("?", "help")],
        (Mode::Normal, Tab::Library) => &[("a", "add PDFs"), ("j/k", "document"), ("h/l", "page"), ("[ ]", "±10 pages"), ("/", "filter"), ("o", "open PDF"), ("?", "help")],
        (Mode::Normal, Tab::Eval) => &[("j/k", "pass"), ("1-6", "tabs"), ("?", "help"), ("q", "quit")],
        (Mode::Normal, _) => &[("j/k", "select"), ("J/K", "scroll page"), ("/", "search"), ("o", "open PDF"), ("?", "help"), ("q", "quit")],
    };
    let mut spans = vec![badge, Span::raw(" ")];
    for (k, what) in keys {
        spans.push(Span::raw(format!(" {k} ")).bold().fg(ACCENT));
        spans.push(Span::raw(format!("{what} ")).fg(MUTED));
    }
    f.render_widget(Line::from(spans), area);
    if let Some((msg, at)) = &app.status {
        if at.elapsed() < Duration::from_secs(4) {
            f.render_widget(Line::from(Span::raw(format!("{msg} ")).fg(YELLOW)).alignment(Alignment::Right), area);
        }
    }
}

/// Page text with a line-number gutter; highlighted lines stand out, and the view opens on the first of them.
fn viewer(f: &mut Frame, area: Rect, v: &Viewer, title: &str, extra: &str, focused: bool) {
    let name = v.page.as_ref().map_or_else(|| title.to_string(), |p| format!("{title} · {} · p.{}", p.doc_title.as_deref().unwrap_or(&p.doc_id), p.page_no));
    let block = panel(&name, focused).title(Line::from(format!(" {extra} ")).fg(MUTED).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);
    if v.page.is_none() {
        let hint = Paragraph::new(vec![Line::raw(""), Line::raw("No page selected").fg(MUTED), Line::raw("select a claim, fact or document to read its page here").fg(MUTED)]).alignment(Alignment::Center);
        f.render_widget(hint, inner);
        return;
    }
    let width = (inner.width as usize).saturating_sub(1).max(1); // text area beside the scrollbar
    let lines: Vec<Line> = v
        .body
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let no = Span::raw(format!("{:>4} ", i + 1)).fg(if v.hl.contains(&i) { YELLOW } else { SEL_BG });
            let text = if v.hl.contains(&i) { Span::raw(l.to_string()).bold().fg(Color::Black).bg(YELLOW) } else { Span::raw(l.to_string()) };
            Line::from(vec![no, text])
        })
        .collect();
    // Scroll is kept in source lines; Paragraph scrolls in wrapped rows.
    let rows = |l: &str| (l.chars().count() + 5).div_ceil(width).max(1); // + 5-column gutter
    let total: usize = v.body.lines().map(rows).sum();
    let top = (v.scroll as usize).min(v.body.lines().count().saturating_sub(1));
    let offset: usize = v.body.lines().take(top).map(rows).sum();
    let [text_area, bar_area] = Layout::horizontal([Constraint::Min(0), Constraint::Length(1)]).areas(inner);
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }).scroll((offset as u16, 0)), text_area);
    let mut sb = ScrollbarState::new(total.saturating_sub(inner.height as usize)).position(offset);
    f.render_stateful_widget(Scrollbar::new(ScrollbarOrientation::VerticalRight).begin_symbol(None).end_symbol(None).thumb_style(Style::new().fg(ACCENT)).track_style(Style::new().fg(SEL_BG)), bar_area, &mut sb);
}

fn input(f: &mut Frame, area: Rect, title: &str, right: &str, value: &str, placeholder: &str, editing: bool) {
    let block = panel(title, editing).title(Line::from(format!(" {right} ")).fg(MUTED).right_aligned());
    let line = if value.is_empty() && !editing {
        Line::from(vec![Span::raw("› ").fg(ACCENT), Span::raw(placeholder).fg(MUTED).italic()])
    } else {
        let mut l = vec![Span::raw("› ").fg(ACCENT), Span::raw(value.to_string())];
        if editing {
            l.push(Span::raw("▏").fg(ACCENT).add_modifier(Modifier::SLOW_BLINK));
            if value.is_empty() {
                l.push(Span::raw(placeholder).fg(MUTED).italic());
            }
        }
        Line::from(l)
    };
    f.render_widget(Paragraph::new(line).block(block), area);
}

fn ask(f: &mut Frame, area: Rect, app: &mut App) {
    let [left, right] = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);
    let [inp, prog, list] = Layout::vertical([Constraint::Length(3), Constraint::Length(4), Constraint::Min(0)]).areas(left);
    let placeholder = format!("ask about {} filings · ↑ for examples", app.stats.docs);
    input(f, inp, "Ask", &format!("⏱ deadline {}s  +/-", app.deadline_ms / 1000), &app.input, &placeholder, app.mode == Mode::Insert);
    progress(f, prog, app);
    claims(f, list, app);
    let extra = app.run.as_ref().and_then(|r| r.claims.get(app.claim_sel)).map_or(String::new(), |c| format!("cite {}/{} · o PDF", (app.cite_sel + 1).min(c.page_ids.len()), c.page_ids.len()));
    viewer(f, right, &app.viewer, "Evidence", &extra, app.mode == Mode::Normal);
}

fn progress(f: &mut Frame, area: Rect, app: &App) {
    let block = panel("Run", false);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [g, s] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(inner);
    let Some(r) = &app.run else {
        f.render_widget(Line::raw("idle · ledger-first, every claim cited and checked against its page").fg(MUTED), g);
        return;
    };
    let ratio = (r.elapsed().as_secs_f64() / r.deadline.as_secs_f64()).clamp(0.0, 1.0);
    let color = if ratio < 0.5 { GREEN } else if ratio < 0.8 { YELLOW } else { RED };
    let label = format!("{} / {}", secs(r.elapsed()), secs(r.deadline));
    f.render_widget(LineGauge::default().ratio(ratio).label(Span::raw(label).bold()).filled_style(Style::new().fg(color)).unfilled_style(Style::new().fg(SEL_BG)).filled_symbol("━").unfilled_symbol("━"), g);
    let line = match &r.done {
        None => Line::from(vec![Span::raw(format!("{} ", spinner(app))).fg(ACCENT), Span::raw(r.phase.clone())]),
        Some(a) => {
            let t = &a.timings_ms;
            let total = (t.engine + t.plan + t.sub_llm + t.synthesis + t.verify).max(1);
            let icon = if a.status == runtime::answer::Status::Complete { Span::raw("✓ ").fg(GREEN) } else { Span::raw("✂ ").fg(YELLOW) };
            let mut spans = vec![icon, Span::raw(format!("{} in {}  ", r.phase, secs(r.elapsed()))).bold()];
            for (name, ms, c) in [("ledger", t.engine, ACCENT), ("plan", t.plan, PURPLE), ("read", t.sub_llm, PURPLE), ("write", t.synthesis, GREEN), ("verify", t.verify, YELLOW)] {
                if ms > 0 {
                    let w = ((ms * 16) / total).max(1) as usize;
                    spans.push(Span::raw("■".repeat(w)).fg(c));
                    spans.push(Span::raw(format!(" {name} {} ", if ms >= 1000 { format!("{:.1}s", ms as f32 / 1000.0) } else { format!("{ms}ms") })).fg(MUTED));
                }
            }
            Line::from(spans)
        }
    };
    f.render_widget(line, s);
}

fn welcome(app: &App) -> Text<'static> {
    let s = &app.stats;
    let mut t = vec![
        Line::raw(""),
        Line::raw("Ask a question about the whole library.").bold(),
        Line::raw(""),
        Line::from(vec![Span::raw(" 1 ").fg(Color::Black).bg(ACCENT), Span::raw(format!("  read the ledger: {} facts pulled from {} pages", thousands(s.facts), thousands(s.pages as u64)))]),
        Line::from(vec![Span::raw(" 2 ").fg(Color::Black).bg(PURPLE), Span::raw("  read the cited pages around those facts")]),
        Line::from(vec![Span::raw(" 3 ").fg(Color::Black).bg(GREEN), Span::raw("  write atomic claims; arithmetic is computed, not guessed")]),
        Line::from(vec![Span::raw(" 4 ").fg(Color::Black).bg(YELLOW), Span::raw("  check every claim against its page before the deadline")]),
        Line::raw(""),
    ];
    if !app.history.is_empty() {
        t.push(Line::raw("Try one (↑ in the box):").fg(MUTED));
        for q in app.history.iter().rev().take(6) {
            let short: String = q.chars().take(70).collect();
            let more = if q.chars().count() > 70 { "…" } else { "" };
            t.push(Line::from(vec![Span::raw("  › ").fg(ACCENT), Span::raw(format!("{short}{more}")).fg(MUTED)]));
        }
    }
    Text::from(t)
}

fn claims(f: &mut Frame, area: Rect, app: &mut App) {
    let Some(r) = &app.run else {
        f.render_widget(Paragraph::new(welcome(app)).block(panel("Answer", false)).wrap(Wrap { trim: false }), area);
        return;
    };
    let verified = r.claims.iter().filter(|c| c.verdict == Some(Verdict::Verified)).count();
    let block = panel("Answer", app.mode == Mode::Normal).title(Line::from(format!(" ✓ {verified}/{} verified ", r.claims.len())).fg(GREEN).right_aligned());
    let width = block.inner(area).width.saturating_sub(4) as usize;
    let mut items: Vec<ListItem> = Vec::new();
    items.push(ListItem::new(Line::from(vec![Span::raw("Q ").bold().fg(PURPLE), Span::raw(r.question.clone()).italic()])));
    for (i, c) in r.claims.iter().enumerate() {
        let (mark, color) = match (c.verdict, r.done.is_some()) {
            (Some(Verdict::Verified), _) => ("✓", GREEN),
            (Some(Verdict::Unverified), _) | (None, true) => ("?", YELLOW),
            (None, false) => (spinner(app), MUTED),
        };
        let mut lines: Vec<Line> = wrap(&c.text, width)
            .into_iter()
            .enumerate()
            .map(|(j, l)| Line::from(vec![Span::raw(if j == 0 { format!("{mark} ") } else { "  ".into() }).fg(color).bold(), Span::raw(l)]))
            .collect();
        let mut cites = vec![Span::raw("  ↳ ").fg(MUTED)];
        for (k, p) in c.page_ids.iter().enumerate() {
            let s = Span::raw(format!(" {p} "));
            // The list's selection background repaints every cell, so mark the open citation by colour, not background.
            cites.push(if i == app.claim_sel && k == app.cite_sel { s.fg(YELLOW).bold().underlined() } else { s.fg(ACCENT) });
        }
        if let Some(sc) = c.score {
            cites.push(Span::raw(format!("  support {sc:.2}")).fg(MUTED));
        }
        lines.push(Line::from(cites));
        items.push(ListItem::new(lines));
    }
    for c in &r.conflicts {
        items.push(ListItem::new(vec![
            Line::from(vec![Span::raw("⚠ documents disagree").bold().fg(RED)]),
            Line::from(vec![Span::raw("  A ").fg(RED), Span::raw(format!("{} ", c.claim_a)), Span::raw(c.page_a.clone()).fg(ACCENT)]),
            Line::from(vec![Span::raw("  B ").fg(RED), Span::raw(format!("{} ", c.claim_b)), Span::raw(c.page_b.clone()).fg(ACCENT)]),
        ]));
    }
    if let Some(e) = &r.error {
        items.push(ListItem::new(Line::raw(format!("error: {e}")).fg(RED)));
    }
    if r.done.is_some() && r.claims.is_empty() {
        items.push(ListItem::new(Line::raw("No supported answer found in the ledger or the pages read.").fg(YELLOW)));
    }
    let mut st = ListState::default().with_selected((!r.claims.is_empty()).then_some(app.claim_sel + 1));
    let list = List::new(items).block(block).highlight_style(Style::new().bg(SEL_BG)).highlight_symbol("▌");
    f.render_stateful_widget(list, area, &mut st);
}

fn summary(f: &mut Frame, area: Rect, app: &mut App) {
    let Some(sm) = &app.summary else {
        let msg = vec![
            Line::raw(""),
            Line::raw("No corpus summary yet.").bold(),
            Line::raw(""),
            Line::raw("It is built offline from the fact ledger, one pass per filing, every point checked against its pages:").fg(MUTED),
            Line::raw({
                let w = app.workspace.display();
                format!("uv run python -m ledger summarise --facts {w}/facts.jsonl --contradictions {w}/contradictions.jsonl --pages {w}/pages.jsonl --index {w}/index --out {w}/summary.json")
            })
            .fg(ACCENT),
        ];
        f.render_widget(Paragraph::new(msg).alignment(Alignment::Center).wrap(Wrap { trim: true }).block(panel("Summary", true)), area);
        return;
    };
    let secs = sm.sections();
    let [left, mid, right] = Layout::horizontal([Constraint::Percentage(24), Constraint::Percentage(38), Constraint::Percentage(38)]).areas(area);
    let w = left.width.saturating_sub(12) as usize;
    let items: Vec<ListItem> = secs
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let ok = x.bullets.iter().filter(|b| b.verdict == Verdict::Verified).count();
            let warn = x.bullets.iter().filter(|b| b.conflict).count();
            let mut t: String = x.title.chars().take(w).collect();
            if x.title.chars().count() > w {
                t.push('…');
            }
            let name = if i == 0 { Span::raw(t).bold().fg(PURPLE) } else { Span::raw(t) };
            ListItem::new(Line::from(vec![name, Span::raw(format!("  ✓{ok}/{}", x.bullets.len() - warn)).fg(MUTED), Span::raw(if warn > 0 { format!(" ⚠{warn}") } else { String::new() }).fg(RED)]))
        })
        .collect();
    let title = format!("Summary · {} pages · {} facts", thousands(sm.page_count), thousands(sm.fact_count));
    let mut st = ListState::default().with_selected(Some(app.sec_sel.min(secs.len().saturating_sub(1))));
    f.render_stateful_widget(List::new(items).block(panel(&title, true).title_bottom(Line::raw(format!(" built {} ", sm.generated_at.get(..16).unwrap_or(&sm.generated_at))).fg(MUTED))).highlight_style(Style::new().bg(SEL_BG).fg(ACCENT)).highlight_symbol("▌"), left, &mut st);
    let Some(sec) = secs.get(app.sec_sel) else { return };
    let block = panel(&sec.title, false);
    let width = block.inner(mid).width.saturating_sub(4) as usize;
    let items: Vec<ListItem> = sec
        .bullets
        .iter()
        .map(|b| {
            let (mark, color) = match (b.conflict, b.verdict) {
                (true, _) => ("⚠", RED),
                (_, Verdict::Verified) => ("✓", GREEN),
                _ => ("?", YELLOW),
            };
            let mut lines: Vec<Line> = wrap(&b.text, width)
                .into_iter()
                .enumerate()
                .map(|(j, l)| Line::from(vec![Span::raw(if j == 0 { format!("{mark} ") } else { "  ".into() }).fg(color).bold(), Span::raw(l)]))
                .collect();
            let mut cites = vec![Span::raw("  ↳ ").fg(MUTED), Span::raw(b.page_ids.iter().take(3).cloned().collect::<Vec<_>>().join("  ")).fg(ACCENT)];
            if b.page_ids.len() > 3 {
                cites.push(Span::raw(format!("  +{}", b.page_ids.len() - 3)).fg(MUTED));
            }
            if let Some(sc) = b.score {
                cites.push(Span::raw(format!("  support {sc:.2}")).fg(MUTED));
            }
            lines.push(Line::from(cites));
            lines.push(Line::raw(""));
            ListItem::new(lines)
        })
        .collect();
    let mut st = ListState::default().with_selected((!sec.bullets.is_empty()).then_some(app.bullet_sel));
    f.render_stateful_widget(List::new(items).block(block).highlight_style(Style::new().bg(SEL_BG)).highlight_symbol("▌"), mid, &mut st);
    viewer(f, right, &app.viewer, "Source", "o PDF", false);
}

fn ledger(f: &mut Frame, area: Rect, app: &mut App) {
    let [left, right] = Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).areas(area);
    let [inp, tbl] = Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(left);
    input(f, inp, "Ledger search", &format!("{} rows", app.facts.len()), &app.query, "a company, metric or year, e.g. 3M capex 2022", app.mode == Mode::Insert);
    let rows: Vec<Row> = app
        .facts
        .iter()
        .map(|x| {
            let flag = if app.conflicted.contains(&x.fact_id) { Cell::from("⚠").fg(RED) } else { Cell::from("") };
            Row::new(vec![flag, Cell::from(x.entity.clone()).fg(PURPLE), Cell::from(x.metric.split(" | ").next().unwrap_or(&x.metric).to_string()), Cell::from(x.value.clone()).bold().fg(GREEN), Cell::from(x.period.clone().unwrap_or_default()).fg(MUTED), Cell::from(x.page_id.clone()).fg(ACCENT)])
        })
        .collect();
    let widths = [Constraint::Length(1), Constraint::Length(12), Constraint::Fill(1), Constraint::Length(14), Constraint::Length(10), Constraint::Length(22)];
    let header = Row::new(["", "Entity", "Metric", "Value", "Period", "Page"]).bold().fg(MUTED);
    let mut st = TableState::default().with_selected((!app.facts.is_empty()).then_some(app.fact_sel));
    let block = if app.facts.is_empty() && app.query.is_empty() { panel("Facts", false).title_bottom(Line::raw(" every row is quoted from a page and links to it ").fg(MUTED)) } else { panel("Facts", app.mode == Mode::Normal) };
    f.render_stateful_widget(Table::new(rows, widths).header(header).block(block).row_highlight_style(Style::new().bg(SEL_BG)).highlight_symbol("▌"), tbl, &mut st);
    let extra = app.facts.get(app.fact_sel).map_or(String::new(), |x| format!("{} · o PDF", format!("{:?}", x.kind).to_lowercase()));
    viewer(f, right, &app.viewer, "Source", &extra, false);
}

fn conflicts(f: &mut Frame, area: Rect, app: &mut App) {
    let [top, bottom] = Layout::vertical([Constraint::Percentage(38), Constraint::Min(0)]).areas(area);
    let rows: Vec<Row> = app
        .pairs
        .iter()
        .map(|(a, b)| {
            Row::new(vec![
                Cell::from(format!("{} · {}", a.entity, a.metric.split(" | ").next().unwrap_or(&a.metric))),
                Cell::from(a.period.clone().unwrap_or_default()).fg(MUTED),
                Cell::from(a.value.clone()).bold().fg(GREEN),
                Cell::from("≠").bold().fg(RED),
                Cell::from(b.value.clone()).bold().fg(YELLOW),
                Cell::from(format!("{}  vs  {}", a.page_id, b.page_id)).fg(ACCENT),
            ])
        })
        .collect();
    let widths = [Constraint::Fill(2), Constraint::Length(10), Constraint::Length(14), Constraint::Length(1), Constraint::Length(14), Constraint::Fill(3)];
    let header = Row::new(["Entity · metric", "Period", "Says", "", "Elsewhere", "Pages"]).bold().fg(MUTED);
    let mut st = TableState::default().with_selected((!app.pairs.is_empty()).then_some(app.pair_sel));
    let title = format!("Contradictions across documents · {}", app.pairs.len());
    f.render_stateful_widget(Table::new(rows, widths).header(header).block(panel(&title, true)).row_highlight_style(Style::new().bg(SEL_BG)).highlight_symbol("▌"), top, &mut st);
    let [a, b] = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(bottom);
    viewer(f, a, &app.viewer, "A", "o PDF", false);
    viewer(f, b, &app.viewer_b, "B", "", false);
}

fn library(f: &mut Frame, area: Rect, app: &mut App) {
    let [left, right] = Layout::horizontal([Constraint::Percentage(38), Constraint::Percentage(62)]).areas(area);
    let job_h = if app.job.is_some() { cli_add::STAGES.len() as u16 + 4 } else { 0 };
    let [job, inp, lst] = Layout::vertical([Constraint::Length(job_h), Constraint::Length(3), Constraint::Min(0)]).areas(left);
    add_job(f, job, app);
    let docs = app.shown_docs();
    input(f, inp, "Library", &format!("{} documents", docs.len()), &app.filter, "filter by company or year", app.mode == Mode::Insert);
    let width = lst.width.saturating_sub(16) as usize;
    let items: Vec<ListItem> = docs
        .iter()
        .map(|d| {
            let mut t: String = d.title.chars().take(width).collect();
            if d.title.chars().count() > width {
                t.push('…');
            }
            let mut spans = vec![Span::raw(t), Span::raw(format!("  {} pp", d.pages.len())).fg(MUTED)];
            if d.scanned {
                spans.push(Span::raw(" OCR").fg(PURPLE));
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let mut st = ListState::default().with_selected((!docs.is_empty()).then_some(app.doc_sel));
    let extra = docs.get(app.doc_sel).map_or(String::new(), |d| format!("{}/{} · h/l [ ] · o PDF", app.page_sel + 1, d.pages.len()));
    f.render_stateful_widget(List::new(items).block(panel("Documents", app.mode == Mode::Normal)).highlight_style(Style::new().bg(SEL_BG).fg(ACCENT)).highlight_symbol("▌"), lst, &mut st);
    if app.docs.is_empty() {
        let hint = Text::from(vec![Line::raw(""), Line::from(vec![Span::raw("No documents yet. Press "), Span::raw(" a ").bold().fg(ACCENT), Span::raw(" to add PDFs.")])]);
        f.render_widget(Paragraph::new(hint).alignment(Alignment::Center).block(panel("Page", false)), right);
        return;
    }
    viewer(f, right, &app.viewer, "Page", &extra, false);
}

fn num(v: &serde_json::Value, path: &[&str]) -> Option<f64> {
    path.iter().try_fold(v, |v, k| v.get(k))?.as_f64()
}

fn eval(f: &mut Frame, area: Rect, app: &mut App) {
    if app.passes.is_empty() {
        f.render_widget(Paragraph::new("No eval passes yet: run `python -m demo.eval` and `python -m demo.failures`.").fg(MUTED).block(panel("Eval", true)), area);
        return;
    }
    let [left, right] = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(area);
    let rows: Vec<Row> = app
        .passes
        .iter()
        .map(|p| {
            let g = |k: &str| num(p, &["sample", k]);
            let n = g("n").unwrap_or(0.0);
            Row::new(vec![
                Cell::from(p["pass"].as_str().unwrap_or("?").to_string()).bold(),
                Cell::from(format!("{:.0}/{n:.0}", g("correct").unwrap_or(0.0))).bold().fg(GREEN),
                Cell::from(format!("{:.0}/{n:.0}", g("baseline_correct").unwrap_or(0.0))).fg(MUTED),
                Cell::from(format!("{:.0}", g("cited_gold_page").unwrap_or(0.0))).fg(ACCENT),
                Cell::from(format!("{:.1}s", g("p50_ms").unwrap_or(0.0) / 1000.0)),
                Cell::from(format!("{:.1}s", g("p95_ms").unwrap_or(0.0) / 1000.0)).fg(MUTED),
            ])
        })
        .collect();
    let widths = [Constraint::Length(5), Constraint::Length(8), Constraint::Length(9), Constraint::Length(9), Constraint::Length(7), Constraint::Length(7)];
    let header = Row::new(["Pass", "Correct", "Baseline", "Gold cite", "p50", "p95"]).bold().fg(MUTED);
    let [tbl, note] = Layout::vertical([Constraint::Min(0), Constraint::Length(8)]).areas(left);
    let mut st = TableState::default().with_selected(Some(app.pass_sel));
    f.render_stateful_widget(Table::new(rows, widths).header(header).block(panel("Passes · FinanceBench sample, re-judged", true)).row_highlight_style(Style::new().bg(SEL_BG)).highlight_symbol("▌"), tbl, &mut st);
    let p = &app.passes[app.pass_sel.min(app.passes.len() - 1)];
    let mut lines = vec![Line::raw(p["note"].as_str().unwrap_or("").to_string()).italic()];
    if let Some(b) = p.pointer("/sample/buckets").and_then(|b| b.as_object()) {
        lines.push(Line::raw(""));
        let parts: Vec<Span> = b.iter().flat_map(|(k, v)| [Span::raw(format!("{k} ")).fg(MUTED), Span::raw(format!("{}  ", v)).bold()]).collect();
        lines.push(Line::from(parts));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(panel("Where the misses are", false)), note);
    let groups: Vec<BarGroup> = app
        .passes
        .iter()
        .map(|p| {
            let ours = num(p, &["sample", "correct"]).unwrap_or(0.0) as u64;
            let base = num(p, &["sample", "baseline_correct"]).unwrap_or(0.0) as u64;
            BarGroup::default().label(Line::from(p["pass"].as_str().unwrap_or("?").to_string()).centered()).bars(&[
                Bar::default().value(ours).style(Style::new().fg(ACCENT)).value_style(Style::new().fg(Color::Black).bg(ACCENT).bold()),
                Bar::default().value(base).style(Style::new().fg(MUTED)).value_style(Style::new().fg(Color::Black).bg(MUTED)),
            ])
        })
        .collect();
    let mut chart = BarChart::default().bar_width(3).bar_gap(0).group_gap(2).block(panel("Correct answers · ours vs dense top-k baseline", false).title_bottom(Line::from(vec![Span::raw(" ■ ours ").fg(ACCENT), Span::raw(" ■ baseline ").fg(MUTED)])));
    for g in groups {
        chart = chart.data(g);
    }
    f.render_widget(chart, right);
}

fn help(f: &mut Frame) {
    let rows = [
        ("Tab / 1-6", "switch screen"),
        ("i  /", "type a question, search or filter"),
        ("⏎", "ask (Ask) · back to browsing (others)"),
        ("↑ ↓ in the box", "example questions and history"),
        ("esc", "stop typing, browse results"),
        ("j k  ↑ ↓", "select claim, fact, contradiction, document"),
        ("h l  ← →", "next citation · summary point · page"),
        ("[ ]", "jump 10 pages"),
        ("J K  PgUp PgDn  wheel", "scroll the page"),
        ("g", "back to the top of the page"),
        ("o", "open the real PDF at this page"),
        ("a", "add PDFs: drag in, paste or type a path"),
        ("+ -", "change the answer deadline"),
        ("q  ctrl-c", "quit"),
    ];
    let lines: Vec<Line> = rows.iter().map(|(k, v)| Line::from(vec![Span::raw(format!("{k:>22}  ")).bold().fg(ACCENT), Span::raw(*v)])).collect();
    let [a] = Layout::vertical([Constraint::Length(rows.len() as u16 + 4)]).flex(Flex::Center).areas(f.area());
    let [a] = Layout::horizontal([Constraint::Length(72)]).flex(Flex::Center).areas(a);
    f.render_widget(Clear, a);
    f.render_widget(Paragraph::new(lines).block(panel("Keys · any key closes", true).padding(Padding::uniform(1))), a);
}

#[cfg(test)]
mod tests {
    use super::{thousands, wrap};

    #[test]
    fn wrap_breaks_on_words_within_width() {
        assert_eq!(wrap("one two three four", 9), vec!["one two", "three", "four"]);
    }

    #[test]
    fn thousands_groups_digits() {
        assert_eq!(thousands(95214), "95,214");
        assert_eq!(thousands(999), "999");
    }
}
