//! A Run's Style, in the Stitch panel: how many times its line is sewn and
//! each of its stitches, as one menu with the thread drawn beside each.
//! Custom is a pattern sewn over and over along the line, typed as numbers
//! or set with a bar for each of its stitches. A strip of cloth over all of
//! it has a line sewn that way.

use crate::app::{Mixed, Setting};
use crate::icons::{self, Icon};
use crate::theme::{self, Form, Pal, pal_ui};
use crate::units;
use eframe::egui::{self, Color32, Pos2, Rect, RectAlign, Sense, Shape, Stroke, Vec2};
use zigzag::{i18n::tr, tr};
use zigzag::params::{MAX_BEAN, MAX_BEAN_COUNT, Params, RunStyle, bean_ok};

mod sewn;

/// Around what's in the box.
const PAD: f32 = 12.0;
/// The strip over the bars: a stitch's ×, and the + between two.
const STRIP: f32 = 18.0;
const BLOCK: f32 = 15.0;
const BLOCK_GAP: f32 = 2.0;
/// A bar's blocks: 1, 3, 5, 7 and 9 times, from the bottom.
const BLOCKS: u32 = MAX_BEAN_COUNT.div_ceil(2);
const BARS: f32 = BLOCKS as f32 * (BLOCK + BLOCK_GAP) - BLOCK_GAP;
const WIDEST_BAR: f32 = 40.0;
const NUMBER: f32 = 19.0;
/// The button that adds a stitch at the end.
const ADD: f32 = 24.0;
const CAPTION: f32 = 15.0;
const HEIGHT: f32 = PAD + STRIP + BARS + NUMBER + PAD + CAPTION + PAD - 2.0;

/// The preview's cloth and thread: the same in a light and a dark window.
const LINEN: Color32 = Color32::from_rgb(235, 230, 219);
const THREAD: Color32 = Color32::from_rgb(43, 94, 168);
const STRAND: Color32 = Color32::from_rgb(169, 198, 242);
const HOLE: Color32 = Color32::from_rgb(22, 52, 95);
const POINTED: Color32 = Color32::from_rgb(217, 72, 15);

/// What the panel remembers of it, beyond the design.
#[derive(Clone)]
struct Kept {
    /// The pattern last worked on: what Custom brings back.
    pattern: Vec<u32>,
    /// Custom was chosen for these objects: it stays so when what's left
    /// of the pattern is a style with a name.
    chosen: Option<egui::Id>,
}

impl Default for Kept {
    fn default() -> Kept {
        Kept { pattern: vec![1, 1, 3, 1, 1, 5], chosen: None }
    }
}

/// Where the line is shown sewn, across the panel, over a Run's settings:
/// drawn by [`rows`], once it's known what's pointed at.
pub(crate) fn cloth(fm: &mut Form) -> Rect {
    let left = fm.ui.max_rect().left();
    let mut cloth = Rect::NOTHING;
    fm.wide(|ui| {
        let (cell, r) = ui.allocate_exact_size(Vec2::new(ui.available_width(), sewn::TALL), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Preview")));
        cloth = Rect::from_min_max(Pos2::new(left.min(cell.left()), cell.top()), cell.max);
    });
    cloth
}

/// A line's pattern as it's shown, and how many times all of it is sewn
/// over. A line with no pattern that's sewn five times or more from end to
/// end (a file's, or an agent's) has no style by name: it's shown as the
/// pattern with as many threads.
fn pattern_of(pr: &Params) -> (Vec<u32>, u32) {
    let (bean, passes) = (pr.run_bean(), pr.run_repeats().max(1));
    if bean == [1] && passes > 3 && passes % 2 == 1 { (vec![passes], 1) } else { (bean.to_vec(), passes) }
}

/// The threads in each stitch of `pattern`, all of it sewn `passes` times.
fn times_over(pattern: &[u32], passes: u32) -> Vec<u32> {
    pattern.iter().map(|n| n * passes).collect()
}

/// The Style row, and for Custom its pattern under it. `cloth`: where the
/// line is shown; `len`: the stitches' length, mm; `of`: the objects it's
/// for.
pub(crate) fn rows(fm: &mut Form, cloth: Rect, pr: &mut Params, mixed: &Mixed, len: f64, of: egui::Id) {
    let id = egui::Id::unique("run-style");
    let bars = id.with("bars");
    let mut kept: Kept = fm.ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut now = match pr.run_style() {
        // (Changed from elsewhere since, it's what it says it is.)
        _ if kept.chosen == Some(of) && pr.bean.as_ref() == Some(&kept.pattern) => RunStyle::Custom,
        style => style,
    };
    let many = mixed.has(Setting::Repeats);
    let (shown, passes) = pattern_of(pr);
    // What Custom starts from: the pattern it has, where it has one.
    let start = if pr.is_redwork() || shown == [1] { kept.pattern.clone() } else { shown.clone() };
    // (Drawn with all the threads there are, where it's sewn over too.)
    let drawn = if now == RunStyle::Custom { times_over(&shown, passes) } else { start.clone() };
    let (picked, pointed) = fm.row(tr("Style"), |ui, lid| style_menu(ui, lid, now, many, &drawn));
    if let Some(style) = picked {
        mixed.set(Setting::Repeats, true);
        kept.chosen = (style == RunStyle::Custom).then_some(of);
        if style == RunStyle::Custom && now != style {
            pr.bean = Some(start.clone());
            pr.set_passes(Some(1));
        }
        pr.set_run_style(style);
        now = style;
    }
    let mut bar = None;
    let (shown, passes) = pattern_of(pr);
    let mut pattern = shown.clone();
    if now == RunStyle::Custom && (!many || mixed.was_set() == Some(Setting::Repeats)) {
        // Open to begin with: it's what Custom is chosen for.
        let was_open = fm.ui.data_mut(|d| *d.get_temp_mut_or(bars, true)) && picked.is_none();
        let (typing, open) = fm.disclosure_row(tr("Pattern"), bars, Some(false), Some(tr("Options")), |ui, lid| {
            numbers(ui, lid, of, &mut pattern)
        });
        if open {
            let left = fm.ui.max_rect().left();
            fm.wide(|ui| {
                // (Under the labels too: the whole width of the panel.)
                let (cell, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEIGHT), Sense::hover());
                let rect = Rect::from_min_max(Pos2::new(left.min(cell.left()), cell.top()), cell.max);
                if !was_open {
                    // (In a short panel, all of it into view.)
                    ui.scroll_to_rect(rect, None);
                }
                bar = editor(ui, rect, &mut pattern, len);
            });
        }
        // (Not till it's all typed: one edit, planned and undone as one.)
        if !typing {
            if pattern != shown {
                kept.chosen = Some(of);
                pr.bean = Some(pattern.clone());
                if pr.run_repeats() != passes {
                    pr.repeats = Some(passes);
                }
            }
            kept.pattern.clone_from(&pattern);
        }
        // A design can sew a pattern over again from end to end too. No
        // style does, so it only shows where one has it.
        if passes > 1 {
            fm.row(tr("Passes"), |ui, _| {
                let (mut n, more) = (passes, passes.to_string());
                let mut of = vec![(1, tr("Single")), (2, tr("Double")), (3, tr("Triple"))];
                if passes > 3 {
                    of.push((passes, &more));
                }
                if theme::segmented_of(ui, "run-passes", &mut n, &of, false) {
                    pr.repeats = Some(n);
                }
            });
        }
    }
    match pointed {
        // What's pointed at in the menu, before it's chosen.
        Some(style) if picked.is_none() => sewn::still(fm.ui, cloth, Some(style), &drawn, None),
        _ => sewn::still(fm.ui, cloth, (!many || picked.is_some()).then_some(now), &times_over(&pattern, passes), bar),
    }
    fm.ui.data_mut(|d| d.insert_temp(id, kept));
}

fn style_name(style: RunStyle) -> &'static str {
    match style {
        RunStyle::Single => tr("Single"),
        RunStyle::Double => tr("Double"),
        RunStyle::Triple => tr("Triple"),
        RunStyle::Redwork => tr("Redwork"),
        RunStyle::Bean => tr("Bean"),
        RunStyle::Beads => tr("Beads"),
        RunStyle::Dashes => tr("Dashes"),
        RunStyle::Custom => tr("Custom"),
    }
}

fn style_tip(style: RunStyle) -> &'static str {
    match style {
        RunStyle::Single => tr("The line is sewn once"),
        RunStyle::Double => tr("The whole line is sewn out and back"),
        RunStyle::Triple => tr("The whole line is sewn three times: out, back and out again"),
        RunStyle::Redwork => tr("For a drawing with branches: out along every line and back, in one go, with no trims"),
        RunStyle::Bean => tr("Each stitch is sewn 3 times before the next: forward, back, forward"),
        RunStyle::Beads => tr("Every third stitch is sewn 5 times, for a bead on the line"),
        RunStyle::Dashes => tr("Three bold stitches, then a single one, over and over"),
        RunStyle::Custom => tr("Choose how many times each stitch is sewn, in a pattern that repeats along the line"),
    }
}

/// The menu: each style's name, and its thread drawn at the right. The one
/// clicked, if one was, and the one pointed at. `custom`: how many threads
/// each stitch of Custom's pattern has, or of the one it would start from.
fn style_menu(ui: &mut egui::Ui, lid: egui::Id, now: RunStyle, many: bool, custom: &[u32]) -> (Option<RunStyle>, Option<RunStyle>) {
    /// How long the drawing is in the menu, and in its button.
    const LONG: f32 = 64.0;
    const SHORT: f32 = 44.0;
    let label = if many { theme::MIXED } else { style_name(now) };
    let narrow = theme::narrow(ui);
    let width = ui.available_width().min(170.0);
    let shown = ui
        .scope(|ui| {
            ui.set_width(width);
            if narrow {
                ui.spacing_mut().button_padding.x = 4.0;
                ui.spacing_mut().icon_width = 10.0;
            }
            let font = egui::TextStyle::Button.resolve(ui.style());
            let name = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::PLACEHOLDER).size().x;
            let s = ui.spacing();
            // (No room for both in a narrow panel: its name says it.)
            let fits = name + SHORT + 2.0 * s.button_padding.x + s.icon_width + 3.0 * s.icon_spacing <= width;
            let menu = egui::ComboBox::from_id_salt("run-style").width(width).truncate().height(600.0);
            let menu = if many || !fits {
                menu.selected_text(label)
            } else {
                menu.selected_text((label, egui::Atom::grow(), style_drawing(now, custom, SHORT)))
            };
            menu.show_ui(ui, |ui| {
                // (Close together, for all of it to show in a short window.)
                ui.spacing_mut().interact_size.y = 24.0;
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().icon_spacing = 16.0;
                let (mut picked, mut pointed) = (None, None);
                for style in RunStyle::NAMED.into_iter().chain([RunStyle::Custom]) {
                    if matches!(style, RunStyle::Bean | RunStyle::Custom) {
                        ui.separator();
                    }
                    // (What's sewn again: all that tells Triple from Bean.)
                    match style {
                        RunStyle::Single => heading(ui, tr("Whole line")),
                        RunStyle::Bean => heading(ui, tr("Each stitch")),
                        _ => {}
                    }
                    let item = (style_name(style), egui::Atom::grow(), style_drawing(style, custom, LONG));
                    let r = ui.selectable_label(!many && now == style, item);
                    let mut says = style_tip(style).to_owned();
                    if style == RunStyle::Redwork {
                        // (The same place in the menus as it's called there.)
                        let menu = [tr("Object"), tr("Path"), tr("Make Redwork")].join(" › ");
                        says = format!("{says}. {}", tr!("Join separate lines with {command}", command = menu));
                    }
                    // (Beside the menu, clear of its other items.)
                    let mut tip = egui::Tooltip::for_enabled(&r).gap(14.0);
                    tip.popup = tip.popup.align(RectAlign::LEFT).align_alternatives(&[RectAlign::RIGHT]);
                    tip.show(|ui| ui.label(says));
                    if r.hovered() || r.has_focus() {
                        pointed = Some(style);
                    }
                    if r.clicked() {
                        picked = Some(style);
                    }
                }
                (picked, pointed)
            })
        })
        .inner;
    let r = shown.response.labelled_by(lid).on_hover_text(if many { label } else { style_tip(now) });
    r.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::ComboBox, true, tr("Style"));
        info.current_text_value = Some(label.to_owned());
        info
    });
    shown.inner.unwrap_or_default()
}

/// Over some of the menu's styles.
fn heading(ui: &mut egui::Ui, text: &str) {
    let left = ui.spacing().button_padding.x as i8;
    let text = egui::RichText::new(text).font(theme::semibold(11.0)).color(pal_ui(ui).secondary);
    egui::Frame::NONE.inner_margin(egui::Margin { left, top: 3, bottom: 1, right: 0 }).show(ui, |ui| ui.label(text));
}

/// The thread of `style`, `long` points of it, in the text's color.
/// `custom`: the threads of each stitch of Custom's.
fn style_drawing(style: RunStyle, custom: &[u32], long: f32) -> egui::Atom<'static> {
    let threads: Vec<u32> = match style.sewn() {
        Some((passes, bean)) => bean.iter().map(|n| n * passes.unwrap_or(2)).collect(),
        None => custom.to_vec(),
    };
    egui::Atom::paint([long, 14.0], move |ui, args| {
        let (p, r) = (ui.painter(), args.rect);
        let stroke = Stroke::new(1.1, args.fallback_text_color);
        let count = threads.len().clamp((long / 7.0) as usize, MAX_BEAN);
        let step = r.width() / count as f32;
        let at = |k: usize| Pos2::new(r.left() + k as f32 * step, r.center().y);
        for (k, &n) in threads.iter().cycle().take(count).enumerate() {
            stitch(p, at(k), at(k + 1), n, stroke);
        }
        if style == RunStyle::Redwork {
            // (Its lines branch, and are all sewn in one go.)
            for (k, up) in [(1, -1.0), (count / 2 + 1, 1.0)] {
                p.line_segment([at(k), at(k + 1) + Vec2::new(step * 0.3, up * 6.0)], stroke);
            }
        }
    })
}

/// How far out a thread bows, of all it does, `t` of the way along its
/// stitch: none at the holes.
fn bow(t: f32) -> f32 {
    // (Rounded, the sine of half a turn is a hair under nothing.)
    (t * std::f32::consts::PI).sin().max(0.0).sqrt()
}

/// One stitch from `a` to `b` with `n` threads in it, spread between its
/// two holes.
fn stitch(p: &egui::Painter, a: Pos2, b: Pos2, n: u32, stroke: Stroke) {
    if n <= 1 {
        p.line_segment([a, b], stroke);
        return;
    }
    let half = (0.9 * n as f32).clamp(1.8, 6.0);
    // (More than five would run together this small.)
    let lines = n.min(5);
    let side = (b - a).normalized().rot90();
    for i in 0..lines {
        let off = half * (2.0 * i as f32 / (lines - 1) as f32 - 1.0);
        let line = (0..=10).map(|t| {
            let t = t as f32 / 10.0;
            a + (b - a) * t + side * off * bow(t)
        });
        p.add(Shape::line(line.collect(), stroke));
    }
}

/// A pattern as it's typed: `1 1 3`.
fn written(pattern: &[u32]) -> String {
    pattern.iter().map(u32::to_string).collect::<Vec<_>>().join(" ")
}

/// The pattern typed as `text`, with spaces, commas or + between its
/// numbers. None where it isn't one: an even number would end a stitch
/// back where it started.
fn read(text: &str) -> Option<Vec<u32>> {
    let each = text.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '+' | '-')).filter(|n| !n.is_empty());
    let pattern = each.map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>()?;
    (bean_ok(&pattern) && pattern.len() <= MAX_BEAN).then_some(pattern)
}

/// The field the pattern is typed in. Whether it's being typed still: then
/// `pattern` is what's typed so far, to show, and it's the line's once the
/// field is left. (Escape leaves it as it was.) Until what's typed is a
/// pattern the last one stands, and it says what one is.
fn numbers(ui: &mut egui::Ui, lid: egui::Id, of: egui::Id, pattern: &mut Vec<u32>) -> bool {
    let id = of.with("bean-numbers");
    // (As it's being typed. Otherwise the pattern there is.)
    let left = !ui.input(|i| i.key_pressed(egui::Key::Escape));
    let typed: Option<String> = ui
        .data(|d| d.get_temp(id))
        .filter(|_| ui.memory(|m| m.has_focus(id) || left && m.had_focus_last_frame(id)));
    let mut text = typed.unwrap_or_else(|| written(pattern));
    let wrong = |text: &str| !text.trim().is_empty() && read(text).is_none();
    let color = if wrong(&text) { pal_ui(ui).error } else { pal_ui(ui).text };
    let width = (ui.available_width() - theme::DISCLOSURE_WIDTH - ui.spacing().item_spacing.x).max(40.0);
    let r = ui
        .add(egui::TextEdit::singleline(&mut text).id(id).desired_width(width).min_size(Vec2::new(width, 0.0)).text_color(color))
        .labelled_by(lid);
    if let Some(now) = read(&text) {
        *pattern = now;
    }
    // (Pressed elsewhere it's left right away: a click takes the focus, but
    // a drag wouldn't, and that can be of another object.)
    if ui.input(|i| i.pointer.any_pressed()) && !r.contains_pointer() {
        r.surrender_focus();
    }
    let typing = r.has_focus();
    // (One or the other: they'd be on top of each other.)
    if typing && wrong(&text) {
        r.show_tooltip_text(tr!("Type 1, 3, 5, 7 or 9 for each stitch, up to {n} of them", n = MAX_BEAN));
    } else {
        r.on_hover_text(tr("How many times each stitch is sewn, one number for each: 1 1 3 sews two stitches once and the next 3 times, over and over along the line"));
    }
    ui.data_mut(|d| {
        if typing {
            d.insert_temp(id, text);
        } else {
            d.remove::<String>(id);
        }
    });
    typing
}

/// What sewing a stitch `n` times is.
fn times(n: u32) -> String {
    match n {
        1 => tr("Sewn once").into(),
        3 => tr("3 times: forward, back, forward").into(),
        _ => tr!("{n} times", n = n),
    }
}

/// How many times a stitch is sewn, its bar pointed at `y`.
fn count_at(bars: Rect, y: f32) -> u32 {
    let up = ((bars.bottom() - y) / (BLOCK + BLOCK_GAP)).floor().clamp(0.0, BLOCKS as f32 - 1.0);
    2 * up as u32 + 1
}

/// Where the bars go in `area`, and the button after them.
fn places(area: Rect, n: usize) -> (Vec<Rect>, Rect, f32) {
    let gap: f32 = match n {
        0..=10 => 7.0,
        11..=MAX_BEAN => 4.0,
        _ => 1.0,
    };
    // (In a narrow panel, no more than leaves the bars most of the room.)
    let gap = gap.min((area.width() - ADD) / (4.0 * n as f32));
    let w = ((area.width() - ADD - gap * (n as f32 + 1.0)) / n as f32).clamp(1.0, WIDEST_BAR);
    let all = n as f32 * (w + gap) + gap + ADD;
    let x = area.left() + ((area.width() - all) / 2.0).max(0.0);
    let bar = |k: usize| {
        Rect::from_min_size(Pos2::new(x + gap + k as f32 * (w + gap), area.top() + STRIP), Vec2::new(w, BARS))
    };
    let add = Rect::from_min_size(Pos2::new(x + all - ADD, area.top() + STRIP), Vec2::new(ADD, BARS));
    ((0..n).map(bar).collect(), add, gap)
}

/// The bars. The stitch pointed at, if one is.
fn editor(ui: &mut egui::Ui, rect: Rect, pattern: &mut Vec<u32>, len: f64) -> Option<usize> {
    let p = pal_ui(ui);
    ui.painter().rect(
        rect,
        8.0,
        if p.dark { theme::mix_rgb(p.dock, Color32::BLACK, 0.25) } else { theme::mix_rgb(p.dock, Color32::BLACK, 0.04) },
        Stroke::new(1.0, p.separator),
        egui::StrokeKind::Inside,
    );
    let area = rect.shrink(PAD);
    let area = Rect::from_min_max(Pos2::new(area.left(), rect.top() + PAD - 2.0), area.max);
    let (bars, add, gap) = places(area, pattern.len());
    let pointed = bars.iter().position(|b| {
        ui.rect_contains_pointer(Rect::from_min_max(
            Pos2::new(b.left(), b.top() - STRIP),
            Pos2::new(b.right(), b.bottom() + NUMBER),
        ))
    });
    let (one, full) = (pattern.len() == 1, pattern.len() >= MAX_BEAN);
    // (Done once they're all drawn, each where it was pointed at.)
    let (mut insert, mut remove) = (None, None);

    let mut to = Vec::new();
    for (k, bar) in bars.iter().enumerate() {
        let id = ui.scope_id().with(("bean-bar", k));
        let mut r = ui.interact(*bar, id, Sense::click_and_drag());
        let name = tr!("Stitch {n}", n = k + 1);
        // (Held down, it goes on to the bars it's dragged across.)
        if let Some(at) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
            let over = bars.iter().position(|b| (b.left()..=b.right()).contains(&at.x));
            to.extend(over.map(|b| (b, count_at(*bar, at.y))));
        }
        if r.clicked() {
            r.request_focus();
        }
        if r.has_focus() {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(id, egui::EventFilter { vertical_arrows: true, ..Default::default() })
            });
            let (up, down) = ui.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
            let n = pattern[k];
            if up {
                to.push((k, (n + 2).min(MAX_BEAN_COUNT)));
            } else if down {
                to.push((k, n.saturating_sub(2).max(1)));
            }
        }
        if let Some(at) = r.hover_pos().filter(|_| !r.dragged()) {
            r = r.on_hover_text(times(count_at(*bar, at.y)));
        }
        r.widget_info(|| egui::WidgetInfo::slider(true, f64::from(pattern[k]), &name));

        let cross = Rect::from_min_size(bar.min - Vec2::new(0.0, STRIP), Vec2::new(bar.width(), STRIP - 2.0));
        let ink = if one {
            p.tertiary.gamma_multiply(0.4)
        } else {
            let name = tr!("Remove stitch {n}", n = k + 1);
            let r = ui
                .interact(cross, ui.scope_id().with(("bean-remove", k)), Sense::click())
                .on_hover_text(tr("Remove this stitch"));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if r.clicked() {
                remove = Some(k);
            }
            if r.hovered() || r.has_focus() { p.error } else { p.secondary }
        };
        icons::paint(ui.painter(), Rect::from_center_size(cross.center(), Vec2::splat(9.0)), Icon::Close, ink);
    }
    for (k, n) in to {
        pattern[k] = n;
    }
    for (k, (bar, &n)) in bars.iter().zip(pattern.iter()).enumerate() {
        blocks(ui, *bar, n, &p);
        ui.painter().text(
            Pos2::new(bar.center().x, bar.bottom() + NUMBER),
            egui::Align2::CENTER_BOTTOM,
            n,
            theme::semibold(12.0),
            if pointed == Some(k) { theme::mix_rgb(POINTED, p.text, 0.25) } else { p.text },
        );
        if ui.memory(|m| m.has_focus(ui.scope_id().with(("bean-bar", k)))) {
            ui.painter().rect_stroke(bar.expand(1.5), 4.0, Stroke::new(1.0, p.accent), egui::StrokeKind::Outside);
        }
    }

    // The + before each of them, where it's pointed at.
    for (k, bar) in bars.iter().enumerate().filter(|_| !full) {
        let between = Rect::from_min_max(
            Pos2::new(bar.left() - gap, bar.top() - STRIP),
            Pos2::new(bar.left(), bar.bottom()),
        );
        let name = tr!("Insert a stitch before stitch {n}", n = k + 1);
        let r = ui
            .interact(between, ui.scope_id().with(("bean-insert", k)), Sense::click())
            .on_hover_text(tr("Insert a stitch here"));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        if r.clicked() {
            insert = Some(k);
        }
        if r.hovered() || r.has_focus() {
            let x = between.center().x;
            let c = Pos2::new(x, between.top() + 8.0);
            ui.painter().vline(x, c.y..=between.bottom() + 2.0, Stroke::new(2.0, p.accent));
            ui.painter().circle_filled(c, 8.0, p.accent);
            icons::paint(ui.painter(), Rect::from_center_size(c, Vec2::splat(10.0)), Icon::Plus, Color32::WHITE);
        }
    }
    add_button(ui, add, full, &p, || insert = Some(bars.len()));

    let every = format!("{} {}", units::field_text(len * pattern.len() as f64), units::current().suffix());
    ui.painter().text(
        Pos2::new(area.left(), add.bottom() + NUMBER + PAD),
        egui::Align2::LEFT_TOP,
        tr!("Repeats every {length}", length = every),
        egui::FontId::proportional(12.0),
        p.secondary,
    );

    if let Some(k) = remove {
        pattern.remove(k);
    } else if let Some(k) = insert {
        pattern.insert(k, 1);
    }
    pointed
}

fn blocks(ui: &egui::Ui, bar: Rect, n: u32, p: &Pal) {
    let off = theme::mix_rgb(p.dock, p.text, if p.dark { 0.10 } else { 0.13 });
    for k in 0..BLOCKS {
        let bottom = bar.bottom() - k as f32 * (BLOCK + BLOCK_GAP);
        let r = Rect::from_min_max(Pos2::new(bar.left(), bottom - BLOCK), Pos2::new(bar.right(), bottom));
        ui.painter().rect_filled(r, 3.0, if 2 * k < n { p.accent } else { off });
    }
}

fn add_button(ui: &mut egui::Ui, r: Rect, full: bool, p: &Pal, mut add: impl FnMut()) {
    let resp = ui
        .interact(r, ui.scope_id().with("bean-add"), if full { Sense::hover() } else { Sense::click() })
        .on_hover_text(tr("Add a stitch"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, !full, tr("Add a stitch")));
    let ink = if full { p.tertiary.gamma_multiply(0.4) } else { p.secondary };
    if !full && (resp.hovered() || resp.has_focus()) {
        ui.painter().rect_filled(r, 5.0, p.hover);
    }
    let edge = r.shrink(0.5);
    let line = [edge.left_top(), edge.right_top(), edge.right_bottom(), edge.left_bottom(), edge.left_top()];
    ui.painter().extend(Shape::dashed_line(&line, Stroke::new(1.0, ink), 3.0, 3.0));
    icons::paint(ui.painter(), Rect::from_center_size(r.center(), Vec2::splat(11.0)), Icon::Plus, ink);
    if resp.clicked() {
        add();
    }
}

#[cfg(test)]
pub(crate) mod tests;
