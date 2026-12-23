//! Dragging a selection in a preview. The box uses fractions of the full
//! image so viewport changes leave the selected area in place.
use eframe::egui;

/// The crop box round the whole picture.
pub(crate) const WHOLE: [f32; 4] = [0., 0., 1., 1.];
/// How near a side or handle, on screen, a drag takes hold of it.
pub(crate) const GRAB: f32 = 8.;

/// The box `c` over the picture at `img`.
pub(crate) fn crop_on_screen(img: egui::Rect, [l, t, r, b]: [f32; 4]) -> egui::Rect {
    egui::Rect::from_min_max(
        img.lerp_inside(egui::vec2(l, t)),
        img.lerp_inside(egui::vec2(r, b)),
    )
}

/// Where the handles of the box at `k` are: its corners and sides.
pub(crate) fn handles(k: egui::Rect) -> [egui::Pos2; 8] {
    [
        k.left_top(),
        k.center_top(),
        k.right_top(),
        k.right_center(),
        k.right_bottom(),
        k.center_bottom(),
        k.left_bottom(),
        k.left_center(),
    ]
}

/// What a drag on the crop box takes hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// A new box, from where it started.
    New,
    /// The box, moved whole.
    Move,
    /// Its sides (two, at a corner).
    Sides { l: bool, t: bool, r: bool, b: bool },
}

/// The crop box being dragged: by what, from where, and as it was.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CropDrag {
    grab: Grab,
    from: egui::Pos2,
    was: [f32; 4],
}

impl CropDrag {
    /// The box with the pointer at `to`.
    fn to(&self, to: egui::Pos2) -> [f32; 4] {
        let [l, t, r, b] = self.was;
        let [x0, y0, x1, y1] = match self.grab {
            Grab::New => [self.from.x, self.from.y, to.x, to.y],
            Grab::Move => {
                let dx = (to.x - self.from.x).clamp(-l, 1. - r);
                let dy = (to.y - self.from.y).clamp(-t, 1. - b);
                [l + dx, t + dy, r + dx, b + dy]
            }
            Grab::Sides {
                l: gl,
                t: gt,
                r: gr,
                b: gb,
            } => [
                if gl { to.x } else { l },
                if gt { to.y } else { t },
                if gr { to.x } else { r },
                if gb { to.y } else { b },
            ],
        };
        // (Whichever way it was dragged.)
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
    }
}

/// What a press at `p` takes hold of, with the box on screen at `k`.
/// `whole`: it's round the whole picture, with nowhere to move to, so a
/// drag across it draws a new one.
fn grab_at(p: egui::Pos2, k: egui::Rect, whole: bool) -> Grab {
    if !k.expand(GRAB).contains(p) {
        return Grab::New;
    }
    // Keep the middle of even a narrow box available to move. The
    // handles still have the full grab distance outside the box.
    let near = |v: f32, side: f32, other: f32| {
        let inside = v >= side.min(other) && v <= side.max(other);
        let reach = if inside {
            GRAB.min((side - other).abs() * 0.33)
        } else {
            GRAB
        };
        (v - side).abs() <= reach && (v - side).abs() <= (v - other).abs()
    };
    let (l, t) = (near(p.x, k.min.x, k.max.x), near(p.y, k.min.y, k.max.y));
    let r = !l && near(p.x, k.max.x, k.min.x);
    let b = !t && near(p.y, k.max.y, k.min.y);
    if l || t || r || b {
        Grab::Sides { l, t, r, b }
    } else if whole {
        Grab::New
    } else {
        Grab::Move
    }
}

/// Take what's dragged by `r` of the crop box over the picture at `img`.
pub(crate) fn follow_crop(
    area: &mut [f32; 4],
    drag: &mut Option<CropDrag>,
    ui: &egui::Ui,
    img: egui::Rect,
    r: &egui::Response,
) {
    let at = |p: egui::Pos2| {
        let v = (p - img.min) / img.size();
        egui::pos2(v.x.clamp(0., 1.), v.y.clamp(0., 1.))
    };
    let on_screen = |c| crop_on_screen(img, c);
    if r.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin())
    {
        let was = *area;
        *drag = Some(CropDrag {
            grab: grab_at(p, on_screen(was), was == WHOLE),
            from: at(p),
            was,
        });
    }
    if r.dragged()
        && let (Some(d), Some(p)) = (*drag, r.interact_pointer_pos())
    {
        *area = d.to(at(p));
    }
    if r.drag_stopped()
        && let Some(d) = drag.take()
    {
        // (A click, or a box dragged shut, leaves it as it was.)
        let size = on_screen(*area).size();
        if size.x < 4. || size.y < 4. {
            *area = d.was;
        }
    }
    // The pointer says what a drag takes hold of.
    let grab = drag
        .map(|d| d.grab)
        .or_else(|| Some(grab_at(r.hover_pos()?, on_screen(*area), *area == WHOLE)));
    if let Some(grab) = grab {
        use egui::CursorIcon as C;
        ui.ctx().set_cursor_icon(match grab {
            Grab::New => C::Crosshair,
            Grab::Move => C::Move,
            Grab::Sides { l, t, r, b } if (l && t) || (r && b) => C::ResizeNwSe,
            Grab::Sides { l, t, r, b } if (r && t) || (l && b) => C::ResizeNeSw,
            Grab::Sides { l, r, .. } if l || r => C::ResizeHorizontal,
            Grab::Sides { .. } => C::ResizeVertical,
        });
    }
}
