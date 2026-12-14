//! All drawing. Nothing here changes state.

use crate::action::Action;
use crate::app::{App, Level, Mode, Tab, AREA_ROWS};
use crate::area;
use crate::config::{OUTPUT_ACTIVE, RING_CCW, RING_CW, RING_SPEED};
use crate::device::Kind;
use crate::ring::Turn;
use crate::{presets, tablet};
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::canvas::{Canvas, Circle, Line as CLine, Rectangle};
use ratatui::widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Row, Table, Tabs, Wrap};
use ratatui::Frame;

const ACCENT: Color = Color::Cyan;
const DIM: Color = Color::DarkGray;

fn bold(c: Color) -> Style {
    Style::new().fg(c).add_modifier(Modifier::BOLD)
}

fn panel(title: impl Into<Line<'static>>, active: bool) -> Block<'static> {
    Block::bordered().title(title).border_style(Style::new().fg(if active { ACCENT } else { DIM }))
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let [head, body, foot] = Layout::vertical([Constraint::Length(3), Constraint::Min(5), Constraint::Length(2)]).areas(f.area());

    let tabs = Tabs::new(Tab::ALL.iter().map(|t| t.title()))
        .select(Tab::ALL.iter().position(|t| *t == app.tab).unwrap_or(0))
        .highlight_style(bold(ACCENT).add_modifier(Modifier::REVERSED))
        .divider("|")
        .block(panel(" wacom-tui ", false));
    f.render_widget(tabs, head);

    match app.tab {
        Tab::Tablet => draw_tablet(f, app, body),
        Tab::Devices => draw_devices(f, app, body),
        Tab::Palette => draw_palette(f, app, body),
        Tab::Help => draw_help(f, body),
    }
    draw_footer(f, app, foot);

    match &app.mode {
        Mode::Edit { buf, cur } => draw_edit(f, app, buf, *cur),
        Mode::PickApp { items } => draw_pick(f, &mut app.list, items),
        Mode::TypeApp { buf } => draw_type_app(f, buf),
        Mode::ConfirmRemoveApp => draw_confirm(f, app),
        Mode::Learn { center_done, slots, center } => draw_learn(f, app, *center_done, slots.len() + usize::from(center.is_some())),
        Mode::Normal => {}
    }
}

fn draw_footer(f: &mut Frame, app: &App, area: Rect) {
    let hints = match (&app.mode, app.tab) {
        (Mode::Normal, Tab::Tablet) if app.selected_input().as_deref() == Some(RING_SPEED) => "←→ slower / faster  enter next speed  d reset  n new app  tab next  q quit",
        (Mode::Normal, Tab::Tablet) if app.selected_area().is_some() => "↑↓ move  ←→ change  a apply to tablet  E export  R reset  tab next  q quit",
        (Mode::Normal, Tab::Tablet) => "↑↓ move  enter edit  d clear  ←→ profile  n new app  x del app  p presets  L teach layout  D start daemon  q quit",
        (Mode::Normal, Tab::Palette) => "↑↓ or click: choose a set   enter or click Install: put it in your profile   tab next  q quit",
        (Mode::Normal, _) => "tab next  1-4 jump  q quit",
        (Mode::Edit { .. }, _) => "enter save  esc cancel  ctrl+u clear   (empty = clear the input)",
        (Mode::PickApp { .. }, _) => "↑↓ choose  enter add  esc cancel",
        (Mode::TypeApp { .. }, _) => "enter add  esc cancel",
        (Mode::ConfirmRemoveApp, _) => "y remove the profile, any other key cancels",
        (Mode::Learn { .. }, _) => "press the keys on the tablet   esc cancel",
    };
    let status = match &app.status {
        Some((m, Level::Err, _)) => Span::styled(m.clone(), bold(Color::Red)),
        Some((m, Level::Ok, _)) => Span::styled(m.clone(), bold(Color::Green)),
        Some((m, Level::Info, _)) => Span::styled(m.clone(), Style::new().fg(Color::Yellow)),
        None => Span::raw(""),
    };
    f.render_widget(Paragraph::new(Text::from(vec![Line::from(status), Line::styled(hints, Style::new().fg(DIM))])), area);
}

// ---------------------------------------------------------------- Tablet

fn draw_tablet(f: &mut Frame, app: &App, area: Rect) {
    let [left, right] = Layout::horizontal([Constraint::Min(48), Constraint::Length(46)]).areas(area);
    draw_drawing(f, app, left);

    let n_inputs = app.inputs().len() as u16;
    let [inputs_area, area_area, info_area, _rest] =
        Layout::vertical([Constraint::Length(n_inputs + 3), Constraint::Length(AREA_ROWS as u16 + 2), Constraint::Length(5), Constraint::Min(0)]).areas(right);
    draw_inputs(f, app, inputs_area);
    draw_area_settings(f, app, area_area);
    draw_info(f, app, info_area);
}

/// Short text shown on a drawn key.
fn short(text: &str, max: usize) -> String {
    if text.chars().count() > max {
        format!("{}…", text.chars().take(max.saturating_sub(1)).collect::<String>())
    } else {
        text.to_string()
    }
}

struct Key {
    y: f64,
    label: String,
    color: Color,
    lit: Option<Color>,
}

fn draw_drawing(f: &mut Frame, app: &App, area: Rect) {
    let [canvas_area, note_area] = Layout::vertical([Constraint::Min(8), Constraint::Length(4)]).areas(area);

    let (tw, th, name) = match app.area_tablet() {
        Some((n, w, h)) => (*w, *h, n.clone()),
        None => (224.0, 148.0, "no tablet reported by Hyprland".to_string()),
    };
    let bw = tw + 116.0;
    let bh = (th + 72.0).max(200.0);
    let (ox, oy) = (80.0, (bh - th) / 2.0);

    let t = &app.cfg.tablet;
    let following = t.output == OUTPUT_ACTIVE;
    let mon = tablet::resolve(&t.output, &app.monitors);
    let a = match mon {
        Some(m) => area::compute(tw, th, m.width, m.height, t.keep_aspect, t.area_percent),
        None => area::compute(tw, th, 0.0, 0.0, false, t.area_percent),
    };

    let (slots, center, taught) = app.layout();
    let selected = app.selected_input();
    let selected_area = app.selected_area().is_some();
    let ring_cx = 30.0;
    let ring_cy = bh / 2.0;
    let has_ring = app.has_ring();
    let turn = app.last_turn.map(|(t, _)| t);
    let ring_flash = app.flash.contains_key(RING_CW) || app.flash.contains_key(RING_CCW);

    // key slot centers, top to bottom: half above the ring, half below
    let n = slots.len();
    let above = if has_ring { n.div_ceil(2) } else { n };
    let key_pos = |i: usize| -> f64 {
        if has_ring {
            if i < above {
                ring_cy + 36.0 + (above - 1 - i) as f64 * 19.0
            } else {
                ring_cy - 36.0 - (i - above) as f64 * 19.0
            }
        } else {
            bh - 22.0 - i as f64 * (bh - 44.0) / n.max(1) as f64
        }
    };

    let style_of = |input: &str| -> (Color, Option<Color>) {
        let (text, _) = app.action_text(input);
        let base = if text.is_some() { Color::White } else { DIM };
        if app.pressed.contains(input) {
            (Color::Green, Some(Color::Green))
        } else if selected.as_deref() == Some(input) {
            (Color::Yellow, Some(Color::Yellow))
        } else if app.flash.contains_key(input) {
            (Color::LightGreen, None)
        } else {
            (base, None)
        }
    };
    let keys: Vec<Key> = slots
        .iter()
        .enumerate()
        .map(|(i, input)| {
            let (text, _) = app.action_text(input);
            let (color, lit) = style_of(input);
            Key { y: key_pos(i), label: text.map(|t| short(&t, 8)).unwrap_or_else(|| format!("{}", i + 1)), color, lit }
        })
        .collect();
    let (center_color, center_lit) = center.as_deref().map(style_of).unwrap_or((DIM, None));

    let ring_color = match (selected.as_deref(), ring_flash) {
        (Some(RING_CW | RING_CCW), _) => Color::Yellow,
        (_, true) => Color::Green,
        _ => Color::Gray,
    };
    let cw_text = app.action_text(RING_CW).0.map(|t| short(&t, 7));
    let ccw_text = app.action_text(RING_CCW).0.map(|t| short(&t, 7));
    let turn_glyph = match turn {
        Some(Turn::Clockwise) => "CW",
        Some(Turn::CounterClockwise) => "CCW",
        None => "",
    };
    let mapped_label = match (mon, following) {
        (Some(m), true) => format!("ACTIVE MONITOR ({})", m.name),
        (Some(m), false) => format!("{}", m.name),
        (None, _) if t.output.is_empty() => "ALL MONITORS".to_string(),
        (None, _) => "NO MONITOR".to_string(),
    };
    let dims = format!("{} x {} mm", a.w, a.h);
    let area_color = if selected_area { Color::Yellow } else { ACCENT };

    // fit the drawing to the cells at the right aspect (a terminal cell is about twice as tall as wide)
    let rows_fit = canvas_area.height.saturating_sub(2) as f64;
    let cols_fit = canvas_area.width.saturating_sub(2) as f64;
    let mut cols = cols_fit;
    let mut rows = cols / (bw / bh * 2.0);
    if rows > rows_fit {
        rows = rows_fit;
        cols = rows * (bw / bh * 2.0);
    }
    let w = (cols.floor() as u16 + 2).min(canvas_area.width);
    let h = (rows.floor() as u16 + 2).min(canvas_area.height);
    let draw_rect = Rect { x: canvas_area.x + (canvas_area.width - w) / 2, y: canvas_area.y + (canvas_area.height - h) / 2, width: w, height: h };
    let unit_per_col = bw / f64::from(w.saturating_sub(2).max(1));
    let center_x = move |x: f64, len: usize| x - len as f64 * unit_per_col / 2.0;

    let title = if taught { format!(" {name}  {tw} x {th} mm ") } else { format!(" {name}  {tw} x {th} mm  (key layout guessed: press L) ") };
    let has_center = center.is_some();
    let canvas = Canvas::default()
        .block(Block::bordered().title(title).border_style(Style::new().fg(DIM)))
        .x_bounds([0.0, bw])
        .y_bounds([0.0, bh])
        .paint(move |ctx| {
            // tablet body and drawing surface
            ctx.draw(&Rectangle { x: 1.0, y: 1.0, width: bw - 2.0, height: bh - 2.0, color: Color::Gray });
            ctx.draw(&Rectangle { x: ox, y: oy, width: tw, height: th, color: DIM });
            // mapped area, hatched so it reads as "this part is live"
            let ay = oy + th - a.y - a.h;
            ctx.draw(&Rectangle { x: ox + a.x, y: ay, width: a.w, height: a.h, color: area_color });
            let mut y = ay + 8.0;
            while y < ay + a.h - 1.0 {
                ctx.draw(&CLine { x1: ox + a.x + 1.0, y1: y, x2: ox + a.x + a.w - 1.0, y2: y, color: Color::Rgb(0, 70, 80) });
                y += 12.0;
            }
            // keys
            for k in &keys {
                ctx.draw(&Rectangle { x: 8.0, y: k.y - 7.0, width: 44.0, height: 14.0, color: k.color });
            }
            // ring and its center button
            if has_ring {
                ctx.draw(&Circle { x: ring_cx, y: ring_cy, radius: 24.0, color: ring_color });
                ctx.draw(&Circle { x: ring_cx, y: ring_cy, radius: 22.0, color: ring_color });
            }
            if has_center {
                ctx.draw(&Circle { x: ring_cx, y: ring_cy, radius: 9.0, color: center_color });
            }
            ctx.layer();
            // labels on top of the shapes
            for k in &keys {
                let st = match k.lit {
                    Some(c) => Style::new().fg(Color::Black).bg(c).add_modifier(Modifier::BOLD),
                    None => Style::new().fg(k.color),
                };
                ctx.print(center_x(30.0, k.label.chars().count()), k.y - 3.0, Span::styled(k.label.clone(), st));
            }
            if has_ring {
                if let Some(t) = &cw_text {
                    ctx.print(center_x(ring_cx, t.chars().count() + 3), ring_cy + 14.0, Span::styled(format!("CW {t}"), Style::new().fg(ring_color)));
                }
                if let Some(t) = &ccw_text {
                    ctx.print(center_x(ring_cx, t.chars().count() + 4), ring_cy - 14.0, Span::styled(format!("CCW {t}"), Style::new().fg(ring_color)));
                }
                if !turn_glyph.is_empty() {
                    ctx.print(center_x(ring_cx, turn_glyph.len()), ring_cy, Span::styled(turn_glyph, bold(Color::Yellow)));
                }
            }
            if let Some(lit) = center_lit {
                ctx.print(ring_cx - 1.0, ring_cy, Span::styled("●", Style::new().fg(Color::Black).bg(lit)));
            }
            let l1 = format!("MAPPED TO {mapped_label}");
            ctx.print(center_x(ox + a.x + a.w / 2.0, l1.chars().count()), ay + a.h / 2.0 + 5.0, Span::styled(l1, bold(area_color)));
            ctx.print(center_x(ox + a.x + a.w / 2.0, dims.chars().count()), ay + a.h / 2.0 - 5.0, Span::styled(dims.clone(), Style::new().fg(area_color)));
        });
    f.render_widget(canvas, draw_rect);

    // plain-words explanation of what the area does
    let managed = if t.manage { Span::styled("applied: the daemon keeps it set", bold(Color::Green)) } else { Span::styled("not applied yet: press a", Style::new().fg(Color::Yellow)) };
    let explain = match (mon, following) {
        (Some(m), true) => format!(
            "Follows focus: the pen controls the monitor that is active now ({}, {}x{}). Move focus to another monitor and the tablet follows. Only the cyan area is live.",
            m.name, m.width, m.height
        ),
        (Some(m), false) => format!("The pen only works inside the cyan area. Its corners are the corners of {} ({}x{}); the rest of the tablet does nothing.", m.name, m.width, m.height),
        (None, _) if following => "Active monitor: waiting for Hyprland to report the focused monitor.".to_string(),
        (None, _) => "No monitor chosen: the whole tablet is stretched over all your monitors together. Pick an Output to lock the aspect ratio and shrink the area.".to_string(),
    };
    f.render_widget(
        Paragraph::new(vec![Line::raw(explain), Line::from(vec![Span::raw("Area state: "), managed])]).wrap(Wrap { trim: true }).block(panel(" What the area does ", false)),
        note_area,
    );
}

fn draw_inputs(f: &mut Frame, app: &App, area: Rect) {
    let rows: Vec<Row> = app
        .inputs()
        .iter()
        .map(|input| {
            if input == RING_SPEED {
                let (step, inherited) = app.cfg.ring_step(app.profile.as_deref());
                let value = format!("‹ {}/turn ›{}", 72 / step.max(1), if inherited { " default" } else { "" });
                let style = if inherited { Style::new().fg(DIM) } else { bold(ACCENT) };
                return Row::new(vec![Line::from("Ring speed"), Line::styled(value, style)]);
            }
            let (text, inherited) = app.action_text(input);
            let shown = match (&text, inherited) {
                (None, _) => Span::styled("-", Style::new().fg(DIM)),
                (Some(t), false) => Span::raw(describe(t)),
                (Some(t), true) => Span::styled(format!("{} (default)", describe(t)), Style::new().fg(DIM)),
            };
            let style = if app.pressed.contains(input) {
                Style::new().fg(Color::Black).bg(Color::Green).add_modifier(Modifier::BOLD)
            } else if app.flash.contains_key(input) {
                Style::new().fg(Color::Green)
            } else {
                Style::new()
            };
            Row::new(vec![Line::from(friendly(app, input)), Line::from(shown)]).style(style)
        })
        .collect();
    let profiles = app.profiles();
    let pos = profiles.iter().position(|p| *p == app.profile).unwrap_or(0) + 1;
    let name = app.profile.as_ref().map(|p| format!("app: {p}")).unwrap_or_else(|| "default".into());
    let table = Table::new(rows, [Constraint::Length(20), Constraint::Min(10)])
        .header(Row::new(vec!["Key", "Action"]).style(bold(ACCENT)))
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ")
        .block(panel(format!(" Keys · profile {name} ({pos}/{}) ", profiles.len()), app.selected_input().is_some()));
    let mut st = app.inputs_state.clone();
    f.render_stateful_widget(table, area, &mut st);
}

fn draw_area_settings(f: &mut Frame, app: &App, area: Rect) {
    let t = &app.cfg.tablet;
    let onoff = |b: bool| if b { "on" } else { "off" };
    let output = match t.output.as_str() {
        "" => "all monitors".to_string(),
        OUTPUT_ACTIVE => match tablet::resolve(&t.output, &app.monitors) {
            Some(m) => format!("active monitor (now {})", m.name),
            None => "active monitor".to_string(),
        },
        name => name.to_string(),
    };
    let rows: Vec<Row> = [
        ("Output (monitor)", output),
        ("Keep monitor shape", onoff(t.keep_aspect).to_string()),
        ("Area size", format!("{} %", t.area_percent)),
        ("Left-handed (180°)", onoff(t.left_handed).to_string()),
        ("Mouse mode (relative)", onoff(t.relative).to_string()),
    ]
    .into_iter()
    .map(|(k, v)| Row::new(vec![Line::from(k), Line::styled(format!("‹ {v} ›"), bold(ACCENT))]))
    .collect();
    let table = Table::new(rows, [Constraint::Length(22), Constraint::Min(8)])
        .row_highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ")
        .block(panel(" Area mapping ", app.selected_area().is_some()));
    let mut st = app.area_state.clone();
    f.render_stateful_widget(table, area, &mut st);
}

fn draw_info(f: &mut Frame, app: &App, area: Rect) {
    let mut lines = Vec::new();
    let raw = app.ring_raw.map(|v| v.to_string()).unwrap_or_else(|| "-".into());
    lines.push(Line::from(vec![
        Span::raw(format!("pad: {}   ring: {raw}   ", if app.has_pad() { "connected" } else { "NOT FOUND" })),
        if app.daemon_running { Span::styled("daemon: running", bold(Color::Green)) } else { Span::styled("daemon: OFF", bold(Color::Red)) },
    ]));
    if !app.daemon_running {
        lines.push(Line::from(vec![Span::styled("keys need it: press ", Style::new().fg(Color::Yellow)), Span::styled("D", bold(Color::White)), Span::styled(" to start now; autostart: ", Style::new().fg(Color::Yellow)), Span::styled("exec-once = wacom-tui daemon", bold(Color::White))]));
    } else {
        lines.push(Line::styled("edits apply within 2 seconds", Style::new().fg(DIM)));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(panel(" Live ", false)), area);
}

fn friendly(app: &App, input: &str) -> String {
    match input {
        RING_CW => "Ring clockwise (CW)".into(),
        RING_CCW => "Ring counter (CCW)".into(),
        _ => {
            let (slots, center, _) = app.layout();
            if center.as_deref() == Some(input) {
                return "Ring center".into();
            }
            match slots.iter().position(|s| s == input) {
                Some(i) => format!("Key {}  ({input})", i + 1),
                None => input.to_string(),
            }
        }
    }
}

fn describe(text: &str) -> String {
    Action::parse(text).map(|a| a.describe()).unwrap_or_else(|e| format!("{text}  [invalid: {e}]"))
}

// ---------------------------------------------------------------- Devices

fn draw_devices(f: &mut Frame, app: &App, area: Rect) {
    let [top, bottom] = Layout::vertical([Constraint::Min(5), Constraint::Length(9)]).areas(area);

    let rows: Vec<Row> = app
        .devices
        .iter()
        .map(|d| {
            let node = d.event.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".into());
            let extras = match d.kind {
                Kind::Pad => format!("{} buttons{}{}", d.buttons.len(), if d.has_ring { ", ring" } else { "" }, if d.has_strip { ", strip" } else { "" }),
                _ => String::new(),
            };
            Row::new(vec![d.model().to_string(), d.kind.label().to_string(), node, format!("{:04x}:{:04x}", d.vendor, d.product), extras])
        })
        .collect();
    let widths = [Constraint::Min(22), Constraint::Length(14), Constraint::Length(18), Constraint::Length(10), Constraint::Min(16)];
    if app.devices.is_empty() {
        let msg = Paragraph::new("No tablet found. Plug it in: this screen updates by itself.\nSupported vendors: Wacom, Huion, XP-Pen, UC-Logic.").block(panel(" Detected tablets ", false));
        f.render_widget(msg, top);
    } else {
        let table = Table::new(rows, widths).header(Row::new(vec!["Tablet", "Part", "Device node", "USB id", "Details"]).style(bold(ACCENT))).block(panel(" Detected tablets ", false));
        f.render_widget(table, top);
    }

    let ok = |b: bool| if b { Span::styled("yes", bold(Color::Green)) } else { Span::styled("no", bold(Color::Red)) };
    let mut lines = vec![
        Line::from(vec![Span::raw("Hyprland reachable:   "), ok(app.hypr_ok)]),
        Line::from(vec![Span::raw("Daemon running:       "), ok(app.daemon_running)]),
        Line::from(format!("Config file:          {}", app.cfg_path.display())),
    ];
    if let Some(e) = &app.cfg_error {
        lines.push(Line::styled(format!("Config problem:       {e}"), bold(Color::Red)));
    }
    for e in &app.input_errors {
        lines.push(Line::styled(e.clone(), bold(Color::Red)));
    }
    if !app.daemon_running {
        lines.push(Line::raw(""));
        lines.push(Line::styled("Keys only work while the daemon runs. Add to your Hyprland config:", Style::new().fg(Color::Yellow)));
        lines.push(Line::styled("    exec-once = wacom-tui daemon", bold(Color::White)));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }).block(panel(" Status ", false)), bottom);
}

// ---------------------------------------------------------------- HotKey Palette

fn draw_palette(f: &mut Frame, app: &mut App, area: Rect) {
    app.palette_hits.clear();
    app.install_btn = None;
    let [left, right] = Layout::horizontal([Constraint::Length(48), Constraint::Min(40)]).areas(area);

    // cards
    let block = panel(" HotKey Palette: pick a set ", true);
    let inner = block.inner(left);
    f.render_widget(block, left);
    let card_h = 3u16;
    let visible = ((inner.height / card_h) as usize).max(1);
    let start = if app.palette_sel >= visible { app.palette_sel + 1 - visible } else { 0 };
    for idx in start..presets::ALL.len().min(start + visible) {
        let p = &presets::ALL[idx];
        let rect = Rect { x: inner.x, y: inner.y + (idx - start) as u16 * card_h, width: inner.width, height: card_h.min(inner.height) };
        let (m, t) = app.preset_status(p);
        let tag = if m == t {
            Span::styled("[x] installed", bold(Color::Green))
        } else if m > 0 {
            Span::styled(format!("[~] {m}/{t}"), bold(Color::Yellow))
        } else {
            Span::styled("[ ]", Style::new().fg(DIM))
        };
        let sel = idx == app.palette_sel;
        let marker = if sel { "▶ " } else { "  " };
        let room = rect.width.saturating_sub(4) as usize;
        let note = if p.note.chars().count() > room { format!("{}…", p.note.chars().take(room.saturating_sub(1)).collect::<String>()) } else { p.note.to_string() };
        let lines = vec![
            Line::from(vec![Span::raw(marker), Span::styled(p.title, bold(Color::White)), Span::raw("  "), tag]),
            Line::styled(format!("  {note}"), Style::new().fg(DIM)),
        ];
        let style = if sel { Style::new().add_modifier(Modifier::REVERSED) } else { Style::new() };
        f.render_widget(Paragraph::new(lines).style(style), rect);
        app.palette_hits.push((rect, idx));
    }

    // preview of the selected set
    let p = &presets::ALL[app.palette_sel.min(presets::ALL.len() - 1)];
    let (target, open) = app.preset_target(p);
    let target_name = target.clone().unwrap_or_else(|| "default".into());
    let block = panel(format!(" {} ", p.title), false);
    let inner = block.inner(right);
    f.render_widget(block, right);
    let [text_area, btn_area] = Layout::vertical([Constraint::Min(3), Constraint::Length(3)]).areas(inner);

    let own = match target.as_deref() {
        None => Some(&app.cfg.buttons),
        Some(a) => app.cfg.apps.get(a),
    };
    let (slots, _, _) = app.layout();
    let mine = |input: &str| own.and_then(|m| m.get(input)).cloned();
    let row = |label: String, wanted: &str, input: Option<&String>| -> Line<'static> {
        let wanted_text = if wanted.is_empty() { "-".to_string() } else { wanted.to_string() };
        let mut spans = vec![Span::styled(format!("{label:<12}"), Style::new().fg(DIM)), Span::styled(format!("{wanted_text:<16}"), bold(ACCENT))];
        if let Some(have) = input.and_then(|i| mine(i)) {
            let same = Action::parse(&have).map(|a| a.to_string()) == Action::parse(wanted).map(|a| a.to_string());
            if same {
                spans.push(Span::styled("already set", Style::new().fg(Color::Green)));
            } else {
                spans.push(Span::styled(format!("yours: {have}, kept"), Style::new().fg(Color::Yellow)));
            }
        }
        Line::from(spans)
    };
    let mut lines = vec![
        Line::raw(p.note),
        Line::raw(""),
        Line::from(vec![
            Span::raw("Goes to: "),
            Span::styled(if target.is_some() { format!("profile {target_name}") } else { "your current profile (default)".to_string() }, bold(Color::White)),
            if target.is_some() && !open { Span::styled("  (app not open now, the profile is created anyway)", Style::new().fg(DIM)) } else { Span::raw("") },
        ]),
        Line::raw(""),
    ];
    for (i, text) in p.keys.iter().enumerate() {
        lines.push(row(format!("Key {}", i + 1), text, slots.get(i)));
    }
    lines.push(row("Ring CW".into(), p.ring_cw, Some(&RING_CW.to_string())));
    lines.push(row("Ring CCW".into(), p.ring_ccw, Some(&RING_CCW.to_string())));
    if let Some(step) = p.ring_step {
        lines.push(Line::from(vec![Span::styled(format!("{:<12}", "Ring speed"), Style::new().fg(DIM)), Span::styled(format!("{}/turn", 72 / step), bold(ACCENT))]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled("Only empty inputs are filled. What you set yourself is never overwritten.", Style::new().fg(DIM)));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), text_area);

    let (m, t) = app.preset_status(p);
    let label = if m == t { "Installed. Click to fill anything still empty".to_string() } else { format!("Install to {}", if target.is_some() { format!("profile {target_name}") } else { "default profile".into() }) };
    let color = if m == t { Color::Gray } else { Color::Green };
    let btn = Paragraph::new(Line::styled(label, Style::new().fg(Color::Black).bg(color).add_modifier(Modifier::BOLD))).alignment(Alignment::Center).block(Block::bordered().border_style(Style::new().fg(color)));
    f.render_widget(btn, btn_area);
    app.install_btn = Some(btn_area);
}

// ---------------------------------------------------------------- Help

fn draw_help(f: &mut Frame, area: Rect) {
    let h = |s: &str| Line::styled(s.to_string(), bold(ACCENT));
    let lines = vec![
        h("How it works"),
        Line::raw("The TUI edits ~/.config/wacom-tui/config.toml. The daemon (wacom-tui daemon) reads the pad and"),
        Line::raw("sends shortcuts to the focused window through Hyprland. Edits apply within 2 seconds."),
        Line::raw(""),
        h("Tablet screen"),
        Line::raw("  The drawing is your tablet. Press a key or turn the ring: it lights up and the cursor jumps to it."),
        Line::raw("  If the keys are drawn in the wrong places press L and press them top to bottom (ring center first)."),
        Line::raw("  Keys do nothing until the daemon runs: press D to start it now, or use exec-once = wacom-tui daemon."),
        Line::raw(""),
        h("Actions"),
        Line::raw("  ctrl+z           a shortcut: modifiers ctrl shift alt super, then one key"),
        Line::raw("  bracketleft      xkb key names work too: Return, Escape, F5, Prior, Next, XF86AudioMute ..."),
        Line::raw("  [  ]  -  =  ,    common punctuation is understood"),
        Line::raw("  !notify-send hi  starts with ! : run a shell command"),
        Line::raw("  !hyprctl dispatch focusmonitor +1   put a pad key on \"next monitor\" (pairs with Output = active monitor)"),
        Line::raw(""),
        h("Profiles"),
        Line::raw("  The default profile works everywhere. Press n for a profile of an app that is open now (krita, blender)."),
        Line::raw("  Screen 3 (or p) is the HotKey Palette: ready-made key sets, installed with one click. They only fill empty keys."),
        Line::raw("  A profile only overrides what it sets, including the ring speed (row \"Ring speed\": faster = more presses per turn)."),
        Line::raw(""),
        h("Area"),
        Line::raw("  The cyan rectangle is the part of the tablet that is live. Its corners are the corners of the chosen monitor."),
        Line::raw("  Output = active monitor: the tablet always controls the monitor that has focus and follows it."),
        Line::raw("  Keep monitor shape makes circles stay round. Area size shrinks it for precision. a applies it."),
        Line::raw("  E writes a hyprland.conf snippet (a fixed copy of the current mapping). R resets everything."),
        Line::raw(""),
        h("Troubleshooting"),
        Line::raw("  No pad found / cannot read: add your user to the `input` group, then log in again."),
        Line::raw("  Wrong ring direction: swap the two ring actions.  Pen side buttons are handled by Hyprland and apps."),
    ];
    let [help, about] = Layout::vertical([Constraint::Min(5), Constraint::Length(9)]).areas(area);
    f.render_widget(Paragraph::new(lines).block(panel(" Help ", false)), help);
    draw_about(f, about);
}

/// Who made this. Links are plain text: most terminals make them clickable.
fn draw_about(f: &mut Frame, area: Rect) {
    let label = |s: &str| Span::styled(format!("{s:<10}"), bold(ACCENT));
    let link = |s: &str| Span::styled(s.to_string(), Style::new().fg(Color::White).add_modifier(Modifier::UNDERLINED));
    let lines = vec![
        Line::from(vec![Span::styled("Aero25x", bold(Color::White)), Span::raw("  indie maker building apps & SaaS. I build products. I share what works.")]),
        Line::from(vec![label("Site"), link("https://just-aero.com")]),
        Line::from(vec![label("X"), link("https://x.com/aero25x"), Span::raw("     "), label("YouTube"), link("https://www.youtube.com/@aero25x")]),
        Line::from(vec![label("GitHub"), link("https://github.com/Aero25x"), Span::raw("     "), label("Telegram"), link("https://t.me/just_aero_official")]),
        Line::raw(""),
        Line::styled("Fully open source (MIT). Anyone can read it, fork it and change it however they need.", bold(Color::Green)),
    ];
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(panel(" About the developer ", false)), area);
}

// ---------------------------------------------------------------- popups

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

fn draw_edit(f: &mut Frame, app: &App, buf: &str, cur: usize) {
    let area = centered(f.area(), 64, 9);
    f.render_widget(Clear, area);
    let input = app.selected_input().unwrap_or_default();
    let feedback = if buf.trim().is_empty() {
        Line::styled("empty: this input will do nothing", Style::new().fg(DIM))
    } else {
        match Action::parse(buf) {
            Ok(a) => {
                let detail = match a.hypr_shortcut_args() {
                    Some(args) => format!("sends {args}"),
                    None => "runs in a shell".to_string(),
                };
                Line::styled(format!("ok: {}  ({detail})", a.describe()), bold(Color::Green))
            }
            Err(e) => Line::styled(format!("invalid: {e}"), bold(Color::Red)),
        }
    };
    let (before, after): (String, String) = (buf.chars().take(cur).collect(), buf.chars().skip(cur).collect());
    let mut rest = after.chars();
    let under = rest.next().map(|c| c.to_string()).unwrap_or_else(|| " ".into());
    let line = Line::from(vec![Span::raw(before), Span::styled(under, Style::new().add_modifier(Modifier::REVERSED)), Span::raw(rest.collect::<String>())]);
    let text = Text::from(vec![Line::styled("Shortcut like ctrl+shift+z, or a command starting with !", Style::new().fg(DIM)), Line::raw(""), line, Line::raw(""), feedback]);
    f.render_widget(Paragraph::new(text).block(Block::bordered().title(format!(" {input} ")).border_style(bold(ACCENT))), area);
}

fn draw_pick(f: &mut Frame, list_state: &mut ListState, items: &[String]) {
    let area = centered(f.area(), 54, (items.len() as u16 + 5).clamp(7, 20));
    f.render_widget(Clear, area);
    let mut rows: Vec<ListItem> = items.iter().map(|c| ListItem::new(c.clone())).collect();
    rows.push(ListItem::new(Line::styled("type a window class by hand...", Style::new().fg(Color::Yellow))));
    let list = List::new(rows)
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ")
        .block(Block::bordered().title(" New app profile: open windows ").border_style(bold(ACCENT)));
    f.render_stateful_widget(list, area, list_state);
}

fn draw_type_app(f: &mut Frame, buf: &str) {
    let area = centered(f.area(), 54, 5);
    f.render_widget(Clear, area);
    let text = Text::from(vec![Line::styled("Window class (see `hyprctl clients`), e.g. krita", Style::new().fg(DIM)), Line::raw(format!("{buf}█"))]);
    f.render_widget(Paragraph::new(text).block(Block::bordered().title(" New app profile ").border_style(bold(ACCENT))), area);
}

fn draw_confirm(f: &mut Frame, app: &App) {
    let area = centered(f.area(), 50, 5);
    f.render_widget(Clear, area);
    let name = app.profile.clone().unwrap_or_default();
    f.render_widget(
        Paragraph::new(format!("Remove profile \"{name}\" and all its mappings?\n\ny = yes, any other key = no"))
            .alignment(Alignment::Center)
            .block(Block::bordered().title(" Remove ").border_style(bold(Color::Red))),
        area,
    );
}

fn draw_learn(f: &mut Frame, app: &App, center_done: bool, done: usize) {
    let area = centered(f.area(), 62, 8);
    f.render_widget(Clear, area);
    let total = app.inputs().iter().filter(|i| i.starts_with("BTN_") || i.starts_with("KEY_")).count();
    let text = if !center_done {
        vec![
            Line::styled("Step 1: press the round button in the middle of the touch ring.", bold(Color::Yellow)),
            Line::raw(""),
            Line::raw("No button there? Press Enter on the keyboard."),
        ]
    } else {
        vec![Line::styled("Now press the keys one by one, from TOP to BOTTOM.", bold(Color::Yellow)), Line::raw(""), Line::raw(format!("{done} of {total} done"))]
    };
    f.render_widget(Paragraph::new(text).block(Block::bordered().title(" Teach the layout ").border_style(bold(ACCENT))), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn render(app: &mut App, w: u16, h: u16) -> String {
        app.sync_states();
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn every_tab_and_popup_draws_at_any_size() {
        let mut app = App::new();
        for (w, h) in [(140u16, 45u16), (120, 40), (80, 24), (40, 10), (20, 5)] {
            for tab in Tab::ALL {
                app.tab = tab;
                for sel in [0, 3, 9, 12, 14] {
                    app.sel = sel;
                    render(&mut app, w, h);
                }
            }
            app.tab = Tab::Tablet;
            app.mode = Mode::Edit { buf: "ctrl+z".into(), cur: 3 };
            render(&mut app, w, h);
            app.mode = Mode::Edit { buf: "nope+z".into(), cur: 6 };
            render(&mut app, w, h);
            app.mode = Mode::PickApp { items: vec!["krita".into(), "blender".into()] };
            render(&mut app, w, h);
            app.mode = Mode::TypeApp { buf: "x".into() };
            render(&mut app, w, h);
            app.mode = Mode::ConfirmRemoveApp;
            render(&mut app, w, h);
            app.mode = Mode::Learn { center: None, center_done: false, slots: vec![] };
            render(&mut app, w, h);
            app.mode = Mode::Learn { center: Some("BTN_0".into()), center_done: true, slots: vec!["BTN_1".into()] };
            render(&mut app, w, h);
            app.mode = Mode::Normal;
        }
    }

    #[test]
    fn tablet_screen_shows_keys_ring_and_area() {
        let mut app = App::new();
        app.tab = Tab::Tablet;
        let screen = render(&mut app, 140, 45);
        assert!(screen.contains("Ring clockwise"), "{screen}");
        assert!(screen.contains("Area mapping"), "{screen}");
        assert!(screen.contains("MAPPED TO"), "{screen}");
    }

    #[test]
    fn active_monitor_is_shown() {
        let mut app = App::new();
        app.cfg.tablet.output = OUTPUT_ACTIVE.into();
        app.tab = Tab::Tablet;
        let screen = render(&mut app, 140, 45);
        assert!(screen.contains("active monitor"), "{screen}");
    }

    #[test]
    fn palette_lists_sets_and_installs_with_a_click() {
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let mut app = App::new();
        app.cfg_error = Some("no saving in tests".into()); // keeps the real config file untouched
        app.cfg = crate::config::Config::default();
        app.tab = Tab::Palette;
        let screen = render(&mut app, 130, 40);
        assert!(screen.contains("HotKey Palette"), "{screen}");
        assert!(screen.contains("Krita") && screen.contains("Blender"), "{screen}");
        assert!(screen.contains("Install to"), "{screen}");
        println!("{screen}");
        let click = |app: &mut App, x: u16, y: u16| app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: y, modifiers: KeyModifiers::NONE });
        // click the second card (Krita) to select it, then the Install button
        let (card, idx) = app.palette_hits[1];
        click(&mut app, card.x + 2, card.y);
        assert_eq!(app.palette_sel, idx);
        render(&mut app, 130, 40);
        let b = app.install_btn.unwrap();
        click(&mut app, b.x + b.width / 2, b.y + 1);
        assert_eq!(app.profile.as_deref(), Some("krita"));
        assert_eq!(app.cfg.apps["krita"]["RING_CW"], "bracketright");
        let screen = render(&mut app, 130, 40);
        assert!(screen.contains("[x] installed"), "{screen}");
        // clicks elsewhere do nothing
        click(&mut app, 0, 0);
        assert_eq!(app.palette_sel, idx);
    }

    #[test]
    fn help_shows_the_developer() {
        let mut app = App::new();
        app.tab = Tab::Help;
        let screen = render(&mut app, 140, 45);
        assert!(screen.contains("just-aero.com"), "{screen}");
        assert!(screen.contains("x.com/aero25x"), "{screen}");
        assert!(screen.contains("t.me/just_aero_official"), "{screen}");
    }

    #[test]
    fn short_labels() {
        assert_eq!(short("ctrl+z", 8), "ctrl+z");
        assert_eq!(short("ctrl+shift+z", 8), "ctrl+sh…");
    }
}
