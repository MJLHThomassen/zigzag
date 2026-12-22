//! What a theme looks like, for Settings › Appearance: ZigZag itself, close
//! up, in the theme's colors.
//!
//! The panels and controls are most of it, since they are what a theme
//! changes: the menus' words, a tool that's picked and ones that aren't, a
//! layer that's selected and one that isn't, a row's name and its field. The
//! design is only a faint patch on the canvas.

use crate::icons::Icon;
use crate::theme::{Pal, mix_rgb, selected_bg, semibold};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use zigzag::i18n::tr;

/// How much of a preview's width the panel takes.
const PANEL: f32 = 0.62;

/// Narrower than this there's no room for words that can be read.
const WORDS_FROM: f32 = 150.0;

/// How tall the preview on a card is.
pub const CARD_H: f32 = 86.0;

pub fn paint(painter: &Painter, rect: Rect, pal: Pal, radius: u8) {
    let painter = &painter.with_clip_rect(painter.clip_rect().intersect(rect));
    if !painter.clip_rect().is_positive() {
        return;
    }
    if rect.width() >= WORDS_FROM {
        close_up(painter, rect, pal, radius);
    } else {
        thumbnail(painter, rect, pal, radius);
    }
    // (Over the parts, so it's whole at the corners.)
    painter.rect_stroke(rect, radius, Stroke::new(1.0, pal.separator), StrokeKind::Inside);
}

/// Text that's cut off at `to` rather than running over what's next to it.
fn words(painter: &Painter, at: Pos2, to: f32, text: &str, font: FontId, color: Color32) -> f32 {
    let clip = Rect::from_min_max(pos2(at.x, at.y - 20.0), pos2(to, at.y + 20.0));
    painter
        .with_clip_rect(painter.clip_rect().intersect(clip))
        .text(at, Align2::LEFT_CENTER, text, font, color)
        .right()
}

fn close_up(painter: &Painter, rect: Rect, pal: Pal, radius: u8) {
    let font = FontId::proportional(8.5);
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 17.0));
    let strip = Rect::from_min_max(bar.left_bottom(), pos2(rect.left() + 21.0, rect.bottom()));
    let panel = Rect::from_min_max(pos2(rect.right() - (rect.width() * PANEL).round(), bar.bottom()), rect.max);
    let canvas = Rect::from_min_max(strip.right_top(), panel.left_bottom());

    // The menus.
    painter.rect_filled(bar, CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 }, pal.toolbar);
    let mut x = bar.left() + 7.0;
    for word in [tr("File"), tr("Edit"), tr("Object")] {
        // (One that isn't whole isn't there: a card's mark is at the end.)
        let g = painter.layout_no_wrap(word.to_string(), font.clone(), pal.text);
        if x + g.size().x > bar.right() - 60.0 {
            break;
        }
        let next = x + g.size().x + 8.0;
        painter.galley(pos2(x, bar.center().y - g.size().y / 2.0), g, pal.text);
        x = next;
    }

    // The tools, the first one picked.
    painter.rect_filled(strip, CornerRadius { nw: 0, ne: 0, sw: radius, se: 0 }, pal.dock);
    for (k, icon) in [Icon::Select, Icon::Pen, Icon::Text].into_iter().enumerate() {
        let at = Rect::from_center_size(pos2(strip.center().x, strip.top() + 13.0 + 21.0 * k as f32), Vec2::splat(17.0));
        if k == 0 {
            painter.rect_filled(at, 4.0, selected_bg(pal));
        }
        crate::icons::paint(painter, at.shrink(3.0), icon, if k == 0 { pal.accent } else { pal.secondary });
    }

    design(painter, canvas, pal);

    // The Layers panel, one selected.
    painter.rect_filled(panel, CornerRadius { nw: 0, ne: 0, sw: 0, se: radius }, pal.dock);
    let head = Rect::from_min_size(panel.min, vec2(panel.width(), 16.0));
    painter.rect_filled(head, 0.0, pal.header);
    words(painter, head.left_center() + vec2(7.0, 0.0), head.right() - 4.0, tr("Layers"), semibold(8.5), pal.text);
    for (k, (name, count)) in [(tr("Fill"), "840"), (tr("Satin"), "265")].into_iter().enumerate() {
        let row = Rect::from_min_size(
            pos2(panel.left() + 3.0, head.bottom() + 3.0 + 16.0 * k as f32),
            vec2(panel.width() - 6.0, 15.0),
        );
        let (ink, faint) = if k == 0 {
            painter.rect_filled(row, 3.0, pal.accent);
            (pal.on_accent(), pal.on_accent().gamma_multiply(0.78))
        } else {
            (pal.text, pal.secondary)
        };
        let eye = Rect::from_center_size(row.left_center() + vec2(9.5, 0.0), Vec2::splat(9.0));
        crate::icons::paint(painter, eye, Icon::Eye, faint);
        let n = painter.text(row.right_center() - vec2(4.0, 0.0), Align2::RIGHT_CENTER, count, FontId::proportional(8.0), faint);
        words(painter, row.left_center() + vec2(19.0, 0.0), n.left() - 3.0, name, font.clone(), ink);
    }

    // A setting's name, and its field.
    let bottom = Rect::from_min_max(pos2(panel.left() + 7.0, panel.bottom() - 18.0), panel.max - vec2(6.0, 4.0));
    let field = Rect::from_min_max(pos2(bottom.right() - 60.0, bottom.top()), bottom.max);
    words(painter, bottom.left_center(), field.left() - 4.0, tr("Spacing"), font.clone(), pal.secondary);
    painter.rect(field, 3.0, pal.control, Stroke::new(1.0, pal.control_border), StrokeKind::Inside);
    words(painter, field.left_center() + vec2(5.0, 0.0), field.right() - 12.0, "0.4 mm", font, pal.text);
    let arrow = Rect::from_center_size(field.right_center() - vec2(7.0, 0.0), Vec2::splat(7.0));
    crate::icons::paint(painter, arrow, Icon::ChevronDown, pal.secondary);

    // Where the parts meet.
    let line = Stroke::new(1.0, pal.separator);
    painter.hline(bar.x_range(), bar.bottom(), line);
    painter.vline(strip.right(), strip.y_range(), line);
    painter.vline(panel.left(), panel.y_range(), line);
}

/// The same with no words, for a picture beside a theme's name.
fn thumbnail(painter: &Painter, rect: Rect, pal: Pal, radius: u8) {
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), (rect.height() * 0.2).round()));
    let panel = Rect::from_min_max(pos2(rect.right() - (rect.width() * PANEL).round(), bar.bottom()), rect.max);
    let canvas = Rect::from_min_max(bar.left_bottom(), panel.left_bottom());
    painter.rect_filled(bar, CornerRadius { nw: radius, ne: radius, sw: 0, se: 0 }, pal.toolbar);
    painter.rect_filled(canvas, CornerRadius { nw: 0, ne: 0, sw: radius, se: 0 }, pal.desk);
    painter.circle_filled(canvas.center(), canvas.size().min_elem() * 0.28, faint(pal));
    painter.rect_filled(panel, CornerRadius { nw: 0, ne: 0, sw: 0, se: radius }, pal.dock);
    let row = |k: f32| {
        let h = panel.height() / 3.0;
        Rect::from_min_size(pos2(panel.left(), panel.top() + h * k), vec2(panel.width(), h)).shrink2(vec2(2.5, 1.0))
    };
    let bar_in = |r: Rect, color: Color32| {
        let r = Rect::from_center_size(r.center(), vec2(r.width() - 6.0, 2.0));
        painter.rect_filled(r, 1.0, color);
    };
    painter.rect_filled(row(0.0), 2.0, pal.accent);
    bar_in(row(0.0), pal.on_accent());
    bar_in(row(1.0), pal.text);
    bar_in(row(2.0), pal.secondary);
    let line = Stroke::new(1.0, pal.separator);
    painter.hline(bar.x_range(), bar.bottom(), line);
    painter.vline(panel.left(), panel.y_range(), line);
}

/// The design's color: just off the canvas's.
fn faint(pal: Pal) -> Color32 {
    mix_rgb(pal.desk, pal.text, 0.14)
}

/// A patch on the canvas, there but not looked at first.
fn design(painter: &Painter, canvas: Rect, pal: Pal) {
    painter.rect_filled(canvas, 0.0, pal.desk);
    let c = canvas.center();
    let r = canvas.size().min_elem() * 0.32;
    painter.circle_filled(c, r, faint(pal));
    // Rows of thread aslant.
    let along = Vec2::angled(-0.5);
    let pitch = 2.6;
    let n = (r / pitch) as i32;
    for k in -n..=n {
        let off = k as f32 * pitch;
        let half = along * ((r - 0.6).powi(2) - off * off).max(0.0).sqrt();
        let mid = c + along.rot90() * off;
        painter.line_segment([mid - half, mid + half], Stroke::new(0.7, mix_rgb(pal.desk, pal.text, 0.06)));
    }
}
