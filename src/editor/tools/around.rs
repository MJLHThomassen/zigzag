//! How far a shape put around a design reaches past it (see
//! `Document::add_shape_around`), and the gap a linked one leaves round it,
//! changed in the Stitch panel: the outline is drawn new at each value from
//! the design's own while it's dragged, and written once it's let go, as
//! one undo step.

use crate::bezier::BezPath;
use crate::document::{Around, Fit};
use std::sync::{Arc, mpsc};
use crate::editor::Editor;
use crate::editor::workspace::Workspace;

/// How far a new appliqué piece reaches past its design, mm.
pub const USUAL_MM: f64 = 3.0;
/// The distances an appliqué piece can have, mm.
pub const RANGE_MM: std::ops::RangeInclusive<f64> = 0.5..=30.0;
/// How far a new shape put around a design reaches past it, mm: as far
/// as an appliqué piece.
pub const SHAPE_MM: f64 = USUAL_MM;
/// The distances a shape around a design can have, mm.
pub const SHAPE_RANGE_MM: std::ops::RangeInclusive<f64> = 0.1..=100.0;
/// The gap a new shape around a design leaves round it, mm.
pub const GAP_MM: f64 = 1.0;
/// The gaps there are, mm.
pub const GAP_RANGE_MM: std::ops::RangeInclusive<f64> = 0.0..=20.0;
/// The gaps the Stitch panel's slider goes over, mm: short, so a small
/// one can be picked by the pointer.
pub const GAP_SLIDER_MM: std::ops::RangeInclusive<f64> = 0.0..=10.0;

/// The pieces last asked for, read from the document once for as long as
/// it's the same: the panel asks on every frame.
#[derive(Default)]
pub struct Found {
    asked: Option<(u64, Vec<usize>)>,
    /// None: not all of them were put around a design.
    pieces: Option<Arc<Vec<Around>>>,
    large: bool,
    // At most one expensive preview at a time. The current Held is
    // the only queued request, however often the pointer moves.
    drawing: Option<mpsc::Receiver<(Held, Vec<(usize, BezPath)>)>>,
    /// The last one of those that's been shown.
    shown: Vec<(usize, BezPath)>,
    /// What was let go, while it's being written: shown until it is.
    landing: Option<Held>,
    /// Whether any of them has pieces to join ([`Around::joins`]).
    joins: bool,
}

/// A distance or gap in hand.
#[derive(Clone, PartialEq)]
pub struct Held {
    uids: Vec<usize>,
    /// The distance shown (design units), when it's being changed.
    pub by: Option<f64>,
    /// The gap shown (design units; None: filled), when it's being changed.
    pub gap: Option<Option<f64>>,
    /// A Background's edge margin shown (design units), when it's being
    /// changed.
    pub margin: Option<f64>,
    /// Whether its pieces are joined, and its smoothness (percent), as
    /// shown, each when it's being changed.
    pub joined: Option<bool>,
    pub smooth: Option<f64>,
}

impl Held {
    /// `fit` with what's being changed.
    fn fit(&self, fit: Fit) -> Fit {
        Fit { joined: self.joined.unwrap_or(fit.joined), smooth: self.smooth.unwrap_or(fit.smooth) }
    }
}

/// What's let go: for which objects, and the distance, gap, margin and fit chosen,
/// each only if it's another than they had.
pub struct Chosen {
    pub uids: Vec<usize>,
    pub by: Option<f64>,
    pub gap: Option<Option<f64>>,
    pub margin: Option<f64>,
    pub joined: Option<bool>,
    pub smooth: Option<f64>,
}

impl Workspace {
    /// What's in hand, or just let go.
    fn held(&self) -> Option<&Held> {
        self.around.as_ref().or(self.around_found.landing.as_ref())
    }

    /// Use the same threshold for preview and for the final XML edit.
    pub fn large_around(&self) -> bool {
        self.around_found.large
    }

    /// The distances (design units) of the objects at `indices` from the
    /// designs they were put around: none unless every one of them was.
    /// While one's dragged, the distance shown.
    pub fn around_distances(&mut self, ed: &Editor, indices: &[usize]) -> Vec<f64> {
        let uids: Vec<usize> =
            indices.iter().filter_map(|&i| ed.doc.shapes.get(i)).map(|s| s.uid).collect();
        if let Some(held) = self.held().filter(|h| h.uids == uids) {
            let pieces = self.around_found.pieces.as_deref().into_iter().flatten();
            return pieces.map(|a| held.by.unwrap_or(a.by)).collect();
        }
        let asked = Some((ed.doc.rev(), uids));
        if self.around_found.asked != asked {
            let pieces = Some(ed.doc.arounds(indices)).filter(|p| p.len() == indices.len());
            let joins = pieces.iter().flatten().any(Around::joins);
            let large = !cfg!(target_arch = "wasm32") && pieces.as_ref().is_some_and(|pieces| {
                let paths = pieces.iter().filter(|a| a.fits()).flat_map(|a| &a.outline);
                paths.clone().take(64).count() >= 64 || paths.map(|p| p.anchors.len()).sum::<usize>() >= 2048
            });
            self.around_found =
                Found { asked, pieces: pieces.map(Arc::new), joins, large, drawing: None, shown: Vec::new(), landing: None };
        }
        self.around_found.pieces.as_deref().into_iter().flatten().map(|a| a.by).collect()
    }

    /// The gaps (design units; None: filled) of the pieces last asked for
    /// by [`Workspace::around_distances`]: none unless every one of them is
    /// linked to its design. While one's changed, the gap shown.
    pub fn around_gaps(&self) -> Vec<Option<f64>> {
        let Some(pieces) = self.around_found.pieces.as_ref().filter(|p| p.iter().all(|a| a.linked)) else {
            return Vec::new();
        };
        if let Some(gap) = self.held().and_then(|h| h.gap) {
            return vec![gap];
        }
        pieces.iter().map(|a| a.gap).collect()
    }

    /// How closely the pieces last asked for follow their designs: none
    /// unless each of them can do so more loosely ([`Around::fits`]). While
    /// that's changed, as it's shown.
    ///
    /// [`Around::fits`]: crate::document::Around::fits
    pub fn around_fits(&self) -> Vec<Fit> {
        let pieces = self.around_found.pieces.as_deref().filter(|p| p.iter().all(Around::fits));
        pieces.into_iter().flatten().map(|a| self.held().map_or(a.fit, |h| h.fit(a.fit))).collect()
    }

    /// Whether any of the shapes last asked for is in pieces that can be
    /// joined, or is joined, as they were before anything was changed: not
    /// so while one's dragged, or the panel's rows would come and go.
    pub fn around_joins(&self) -> bool {
        self.around_found.joins
    }

    /// Whether every one of the pieces last asked for was made by Add
    /// Appliqué Around (see [`Around::applique`]): sewn as an appliqué, it
    /// has the appliqué's rows, not a shape's.
    ///
    /// [`Around::applique`]: crate::document::Around::applique
    pub fn around_applique(&self) -> bool {
        self.around_found.pieces.as_ref().is_some_and(|p| !p.is_empty() && p.iter().all(|a| a.applique))
    }

    /// The edge margin (design units) of the pieces last asked for, when
    /// they're all Backgrounds (see [`Around::background`]). While it's
    /// dragged, the margin shown.
    ///
    /// [`Around::background`]: crate::document::Around::background
    pub fn around_background(&self) -> Option<f64> {
        let pieces = self.around_found.pieces.as_ref()?;
        let first = pieces.first()?.background?;
        let held = self.held().and_then(|h| h.margin);
        pieces.iter().all(|a| a.background.is_some()).then_some(held.unwrap_or(first))
    }

    /// Whether any of the pieces last asked for is a drawn shape used as a
    /// shape around (it has no distance).
    pub fn around_drawn(&self) -> bool {
        self.around_found.pieces.as_deref().into_iter().flatten().any(|a| a.edge.is_some())
    }

    /// Show the pieces last asked for `by` units from their designs,
    /// without writing it: see [`Workspace::take_around`].
    pub fn show_around(&mut self, ed: &mut Editor, by: f64) {
        self.show(ed, |held| held.by = Some(by));
    }

    /// Show the linked pieces last asked for with a gap of `gap` units
    /// round their designs (None: filled), without writing it.
    pub fn show_around_gap(&mut self, ed: &mut Editor, gap: Option<f64>) {
        self.show(ed, |held| held.gap = Some(gap));
    }

    /// Show the Background last asked for `margin` units in from the hoop's
    /// edge, without writing it.
    pub fn show_background_margin(&mut self, ed: &mut Editor, margin: f64) {
        self.show(ed, |held| held.margin = Some(margin));
    }

    /// Show the linked pieces last asked for joined, or each on its own,
    /// without writing it.
    pub fn show_around_joined(&mut self, ed: &mut Editor, joined: bool) {
        self.show(ed, |held| held.joined = Some(joined));
    }

    /// Show the linked pieces last asked for `smooth` percent smooth,
    /// without writing it.
    pub fn show_around_smooth(&mut self, ed: &mut Editor, smooth: f64) {
        self.show(ed, |held| held.smooth = Some(smooth));
    }

    fn show(&mut self, ed: &mut Editor, change: impl FnOnce(&mut Held)) {
        let Some((_, uids)) = &self.around_found.asked else {
            return;
        };
        let mut held = self.around.clone().unwrap_or_else(|| Held {
            uids: uids.clone(),
            by: None,
            gap: None,
            margin: None,
            joined: None,
            smooth: None,
        });
        change(&mut held);
        if self.around.as_ref() == Some(&held) {
            return;
        }
        self.around = Some(held);
        self.draw_around(ed);
    }

    fn draw_around(&mut self, ed: &mut Editor) {
        let Some(held) = self.around.clone() else { return };
        let found = &mut self.around_found;
        if found.drawing.is_some() { return; }
        let Some(pieces) = found.pieces.clone() else { return };
        let edge = held.margin.and_then(|m| ed.doc.hoop_edge(m));
        let draw = move || {
            let paths = pieces.iter().map(|a| {
                let by = held.by.unwrap_or(a.by);
                let gap = held.gap.unwrap_or(a.gap);
                let fit = held.fit(a.fit);
                let path = match &edge {
                    Some(edge) if a.background.is_some() => {
                        Around { edge: Some(edge.clone()), ..a.clone() }.drawn(by, gap, fit)
                    }
                    _ => a.drawn(by, gap, fit),
                };
                (a.index, path)
            }).collect::<Vec<_>>();
            (held, paths)
        };
        if found.large {
            let (tx, rx) = mpsc::channel();
            // If a preview worker can't start, keep the last good image.
            // Releasing the slider still applies the exact edit.
            if std::thread::Builder::new().name("surround-preview".into())
                .spawn(move || { let _ = tx.send(draw()); }).is_ok()
            {
                found.drawing = Some(rx);
            }
        } else {
            Self::preview_around(ed, &draw().1);
        }
    }

    fn preview_around(ed: &mut Editor, paths: &[(usize, BezPath)]) {
        for (i, path) in paths {
            ed.doc.preview_path(*i, path);
        }
        ed.dirty = true;
    }

    /// Poll while dragging. True requests another frame. A result is only
    /// valid for the document it was drawn for. Late for the value there is
    /// now, it's shown while the next is drawn.
    pub fn poll_around(&mut self, ed: &mut Editor) -> bool {
        let Some(rx) = self.around_found.drawing.take() else { return false };
        let Some((rev, uids)) = &self.around_found.asked else { return false };
        if *rev != ed.doc.rev() || self.around.as_ref().is_none_or(|h| &h.uids != uids) {
            return false;
        }
        match rx.try_recv() {
            Ok((held, paths)) => {
                Self::preview_around(ed, &paths);
                self.around_found.shown = paths;
                if self.around.as_ref() != Some(&held) {
                    self.draw_around(ed);
                }
            }
            Err(mpsc::TryRecvError::Empty) => self.around_found.drawing = Some(rx),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        self.around_found.drawing.is_some()
    }

    /// Let go of a distance or gap: the document is as it was before, and
    /// what was chosen for which objects, if it's another than they had.
    pub fn take_around(&mut self, ed: &mut Editor) -> Option<Chosen> {
        let held = self.around.take()?;
        self.around_found.drawing = None;
        self.around_found.landing = None;
        ed.doc = ed.stable.clone();
        ed.dirty = true;
        let pieces = self.around_found.pieces.as_deref().into_iter().flatten();
        let by = held.by.filter(|by| !pieces.clone().all(|a| (a.by - by).abs() < 1e-6));
        let gap = held.gap.filter(|g| !pieces.clone().all(|a| a.gap == *g));
        let margin = held.margin.filter(|m| !pieces.clone().all(|a| a.background == Some(*m)));
        let joined = held.joined.filter(|j| !pieces.clone().all(|a| a.fit.joined == *j));
        let smooth = held.smooth.filter(|s| !pieces.clone().all(|a| a.fit.smooth == *s));
        let changed = by.is_some() || gap.is_some() || margin.is_some() || joined.is_some() || smooth.is_some();
        if changed && self.around_found.large {
            self.around_found.landing = Some(held.clone());
        }
        changed.then_some(Chosen { uids: held.uids, by, gap, margin, joined, smooth })
    }

    /// What was let go is being written in the background, which takes a
    /// while: what was last shown of it stays on the canvas till then.
    pub fn land_around(&mut self, ed: &mut Editor) {
        if self.around_found.landing.is_some() {
            Self::preview_around(ed, &self.around_found.shown);
        }
    }

    /// It's been written, or won't be: the document is as it was before.
    pub fn landed_around(&mut self, ed: &mut Editor) {
        if self.around_found.landing.take().is_some() {
            ed.doc = ed.stable.clone();
            ed.dirty = true;
        }
    }
}
