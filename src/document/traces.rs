//! A live trace is ordinary stitchable SVG under one movable frame.
//! Its source and mask use the same shared, non-rendering defs as photos.
use super::*;
use crate::geom::{affine_inv, affine_mul};
use references::{ReferenceSource, embedded_raster_data};
use std::sync::Arc;

pub(super) const SOURCE: &str = "data-zigzag-trace";
pub(super) const MASK: &str = "data-zigzag-trace-mask";
const SETTINGS: &str = "data-zigzag-trace-settings";

#[derive(Clone, Debug, PartialEq)]
pub struct SavedTrace {
    pub original: Arc<str>,
    pub mask: Option<Arc<str>>,
    pub settings: String,
}

pub(super) fn live_groups(xml: &str, sources: &[ReferenceSource]) -> Result<HashSet<String>> {
    let mut groups = HashSet::new();
    if sources.is_empty() || !xml.contains(SOURCE) {
        return Ok(groups);
    }
    let doc = svg::parse_xml(xml)?;
    let pictures = references::photo_pictures(&doc, sources);
    for node in doc.descendants().filter(|n| n.has_tag_name("g")) {
        if let (Some(id), Some(src)) = (node.attribute("id"), node.attribute(SOURCE))
            && node.has_attribute(SETTINGS)
            && pictures.get(src).is_some_and(|s| s.embedded_raster)
        {
            groups.insert(id.to_owned());
        }
    }
    Ok(groups)
}

impl Document {
    pub fn has_traces(&self) -> bool {
        !self.traces.is_empty()
    }

    pub fn is_trace_group(&self, id: &str) -> bool {
        self.traces.contains(id)
    }

    pub fn trace_id(&self, index: usize) -> Option<&str> {
        if self.traces.is_empty() {
            return None;
        }
        self.shapes
            .get(index)?
            .groups
            .iter()
            .find(|g| self.traces.contains(*g))
            .map(String::as_str)
    }

    pub(super) fn require_editable_paths(
        &self,
        indices: impl IntoIterator<Item = usize>,
    ) -> Result<()> {
        for i in indices {
            self.require_untraced([i])?;
            // (Its outline is the hoop's and the design's.)
            anyhow::ensure!(
                !self.shapes.get(i).is_some_and(|s| s.background),
                super::around::BACKGROUND_HELD
            );
        }
        Ok(())
    }

    /// For what's added to a shape, its outline left as it is.
    pub(super) fn require_untraced(&self, indices: impl IntoIterator<Item = usize>) -> Result<()> {
        anyhow::ensure!(
            !indices.into_iter().any(|i| self.trace_id(i).is_some()),
            "Convert the trace to stitches before editing paths"
        );
        Ok(())
    }

    /// Those of `indices` in a live trace whose box meets `area`.
    pub(super) fn traces_in(&self, indices: &[usize], area: (P, P)) -> Vec<usize> {
        let (lo, hi) = area;
        indices
            .iter()
            .copied()
            .filter(|&i| self.trace_id(i).is_some())
            .filter(|&i| {
                let b = svg::shapes_bounds(std::slice::from_ref(&self.shapes[i]));
                b.min.x <= hi.x && lo.x <= b.max.x && b.min.y <= hi.y && lo.y <= b.max.y
            })
            .collect()
    }

    pub fn trace_members(&self, id: &str) -> Vec<usize> {
        (0..self.shapes.len())
            .filter(|&i| self.trace_id(i) == Some(id))
            .collect()
    }

    /// Include the entire trace even when a direct click hit just one path.
    pub fn expand_traces(&self, indices: &mut Vec<usize>) {
        if self.traces.is_empty() {
            return;
        }
        let groups: HashSet<_> = indices.iter().filter_map(|&i| self.trace_id(i)).collect();
        if groups.is_empty() {
            return;
        }
        let mut seen: HashSet<_> = indices.iter().copied().collect();
        indices.extend(
            (0..self.shapes.len()).filter(|&i| {
                self.trace_id(i).is_some_and(|g| groups.contains(g)) && seen.insert(i)
            }),
        );
    }

    pub(super) fn layout_ids(&self, indices: &[usize]) -> Vec<String> {
        if self.traces.is_empty() {
            return self.element_ids(indices);
        }
        let mut seen = HashSet::new();
        indices
            .iter()
            .filter_map(|&i| {
                let id = self.trace_id(i).unwrap_or(&self.shapes.get(i)?.id);
                (!id.is_empty() && seen.insert(id)).then(|| id.to_owned())
            })
            .collect()
    }

    pub fn saved_trace(&self, id: &str) -> Result<SavedTrace> {
        let doc = svg::parse_xml(&self.xml)?;
        let group = doc
            .descendants()
            .find(|n| n.has_tag_name("g") && n.attribute("id") == Some(id))
            .context("Trace not found")?;
        let pictures = references::photo_pictures(&doc, &self.references);
        let get = |attr: &str| -> Option<Arc<str>> {
            let source = pictures.get(group.attribute(attr)?)?;
            source.embedded_raster.then(|| source.source.clone())
        };
        Ok(SavedTrace {
            original: get(SOURCE).context("Missing trace picture")?,
            mask: get(MASK),
            settings: group
                .attribute(SETTINGS)
                .context("Missing trace settings")?
                .to_owned(),
        })
    }

    /// How much bigger a trace is now than what was put in its frame.
    pub fn trace_scale(&self, id: &str) -> Option<f64> {
        let doc = svg::parse_xml(&self.xml).ok()?;
        let group = doc.descendants().find(|n| n.has_tag_name("g") && n.attribute("id") == Some(id))?;
        let inner = group.children().find(|n| n.is_element())?;
        // (Its own turns and stretches, and those of the groups it's in.)
        let m = group.ancestors().filter(|n| n.has_tag_name("g")).chain([inner]);
        let scale = m
            .filter_map(|n| Some(edit::parse_transform(n.attribute("transform")?)))
            .map(|m| (m[0] * m[3] - m[1] * m[2]).abs())
            .product::<f64>()
            .sqrt();
        (scale.is_finite() && scale > 0.).then_some(scale)
    }

    fn keep_picture(&mut self, data: Arc<str>) -> Result<String> {
        anyhow::ensure!(
            embedded_raster_data(&data).is_some(),
            "Expected an embedded raster"
        );
        let (id, tag) = self.photo_picture_for(ReferenceSource::new(data))?;
        if let Some(tag) = tag {
            insert_before_root_close(&mut self.xml, &tag)?;
        }
        Ok(id)
    }

    /// Whether object `i` is one of a live trace's paths: what it's sewn
    /// as is its trace's, until that's converted. (A photo's is its own.)
    pub fn traced_path(&self, i: usize) -> bool {
        self.trace_id(i).is_some() && self.shapes[i].photo.is_none()
    }

    /// Wrap a freshly added SVG or photo. The outer matrix maps a standard
    /// 100-unit square onto the visible bounds. A retrace keeps the frame's
    /// center, turn and scale: the frame grows or shrinks with what's in it
    /// (a crop, a background taken out), so the artwork isn't stretched.
    /// Threads changed since the last trace stay changed.
    pub fn keep_trace(
        &mut self,
        added: &[usize],
        saved: SavedTrace,
        replace: Option<&str>,
    ) -> Result<Vec<usize>> {
        self.keep_trace_of(added, [0., 0., 1., 1.], saved, replace)
    }

    /// [`Document::keep_trace`], where what's added is only `part` of its
    /// picture (left, top, right and bottom, as parts of its width and
    /// height). The frame is the whole picture's: with more or less of it
    /// sewn, the rest stays where it is.
    pub fn keep_trace_of(
        &mut self,
        added: &[usize],
        part: [f64; 4],
        saved: SavedTrace,
        replace: Option<&str>,
    ) -> Result<Vec<usize>> {
        let first = *added.first().context("Nothing to trace")?;
        let uid = self.shapes.get(first).context("Missing trace")?.uid;
        let mut bounds = crate::geom::Bounds::empty();
        for &i in added {
            let shape = self.shapes.get(i).context("Missing trace object")?;
            let b = svg::shapes_bounds(std::slice::from_ref(shape));
            if !b.is_empty() {
                bounds.add(b.min);
                bounds.add(b.max);
            }
        }
        anyhow::ensure!(!bounds.is_empty(), "Empty trace");
        if part != [0., 0., 1., 1.] {
            let [left, top, right, bottom] = part;
            anyhow::ensure!(left < right && top < bottom, "Invalid part of the picture");
            let whole = P::new(bounds.width() / (right - left), bounds.height() / (bottom - top));
            let corner = bounds.min - P::new(left * whole.x, top * whole.y);
            bounds.add(corner);
            bounds.add(corner + whole);
        }
        let center = bounds.center();
        let w = bounds.width().max(1.) / 100.;
        let h = bounds.height().max(1.) / 100.;
        let frame = affine_mul(
            affine_inv(self.root_transform()?).context("Invalid canvas")?,
            [
                w / PX_TO_UNITS,
                0.,
                0.,
                h / PX_TO_UNITS,
                (center.x + self.offset.x) / PX_TO_UNITS,
                (center.y + self.offset.y) / PX_TO_UNITS,
            ],
        );
        let normalize = affine_inv(frame).context("Invalid trace frame")?;
        self.sync()?;
        let source = self.keep_picture(saved.original)?;
        let mask = match saved.mask {
            Some(data) => format!(r#" {MASK}="{}""#, self.keep_picture(data)?),
            None => String::new(),
        };
        let doc = svg::parse_xml(&self.xml)?;
        let by_id = elements_by_id(&doc);
        let child_id = &self
            .shapes
            .iter()
            .find(|s| s.uid == uid)
            .context("Missing trace contents")?
            .id;
        let child = by_id[child_id.as_str()]
            .ancestors()
            .find(|n| n.parent_element() == Some(doc.root_element()))
            .context("Missing trace wrapper")?;
        let old = replace
            .map(|id| {
                anyhow::ensure!(self.traces.contains(id), "Trace no longer exists");
                by_id.get(id).copied().context("Missing trace frame")
            })
            .transpose()?;
        let id = match replace {
            Some(id) => id.to_string(),
            None => loop {
                self.next_group += 1;
                let id = format!("Trace-{}", self.next_group);
                if !by_id.contains_key(id.as_str()) {
                    break id;
                }
            },
        };
        let previous = self.trace_members(&id);
        let pos = previous.first().copied();
        // A Cross trace has one object per original paint. Two can have
        // the same thread now. Match by paint before rebuilding the XML
        // so dependents never see an intermediate set of unkeyed objects.
        let mut crosses = HashMap::new();
        for &i in &previous {
            let s = &self.shapes[i];
            if s.params.kind == Some(Kind::Cross) {
                crosses.insert(s.paint, (i, s.params.clone()));
            }
        }
        let range = child.range();
        let within: Vec<_> = self
            .shapes
            .iter()
            .filter_map(|s| Some((s, *by_id.get(s.id.as_str())?)))
            .filter(|(_, node)| range.contains(&node.range().start))
            .collect();
        let keys: Vec<_> = self
            .keys_passed(&previous, &by_id, &within)
            .into_iter()
            .map(|(node, keys)| {
                let (at, value) = self.key_write(node, &keys);
                (at.start - range.start..at.end - range.start, value)
            })
            .collect();
        // (Which of its threads the Background isn't cut out round.)
        let on: HashSet<[u8; 3]> =
            previous.iter().filter(|&&i| !self.off_background(i)).map(|&i| self.shapes[i].paint).collect();
        let off: HashSet<[u8; 3]> = previous.iter().map(|&i| self.shapes[i].paint).filter(|c| !on.contains(c)).collect();
        let all_off = on.is_empty();
        if !crosses.is_empty() {
            let matched: HashSet<_> =
                within.iter().filter(|(s, _)| s.params.kind == Some(Kind::Cross)).map(|(s, _)| s.paint).collect();
            for (paint, (_, p)) in &crosses {
                anyhow::ensure!(matched.contains(paint) || !(p.stop == Some(true) || p.trim == Some(true)
                    || p.trim_before == Some(true) || p.join.is_some() || p.via.is_some()),
                    "This change removes a traced color with a stop, trim or join. Clear its sewing commands first.");
            }
        }
        let contents = apply_edits(&self.xml[range], keys);
        let flags = pos.map(|i| (self.shapes[i].params.lock, self.shapes[i].params.hide));
        let recolored: HashMap<[u8; 3], [u8; 3]> = self
            .trace_members(&id)
            .iter()
            .map(|&i| &self.shapes[i])
            .filter(|s| s.photo.is_none() && s.color != s.paint)
            .map(|s| (s.paint, s.color))
            .collect();
        let matrix = old
            .map(|g| {
                let matrix = g
                    .attribute("transform")
                    .map(edit::parse_transform)
                    .unwrap_or(crate::geom::IDENTITY);
                // The old contents' own size is in what normalized them.
                let was = g
                    .children()
                    .find(|n| n.is_element())
                    .and_then(|n| n.attribute("transform"))
                    .map(edit::parse_transform);
                let grown = was.map_or((1., 1.), |m| (frame[0] * m[0], frame[3] * m[3]));
                affine_mul(matrix, [grown.0, 0., 0., grown.1, 0., 0.])
            })
            .unwrap_or(frame);
        let name = old
            .and_then(|g| g.attribute(GROUP_NAME_ATTR))
            .unwrap_or("Trace");
        self.next_group += 1;
        let body = format!(
            r#"<g id="{}" {GROUP_NAME_ATTR}="{}" transform="{}" {SOURCE}="{source}"{mask} {SETTINGS}="{}"><g id="tl-added-{}" transform="{}">{}</g></g>"#,
            xml_escape(&id),
            xml_escape(name),
            edit::fmt_matrix(matrix),
            xml_escape(&saved.settings),
            self.next_group,
            edit::fmt_matrix(normalize),
            contents
        );
        let edits = if let Some(old) = old {
            vec![(old.range(), body), (child.range(), String::new())]
        } else {
            vec![(child.range(), body)]
        };
        self.xml = apply_edits(&self.xml, edits);
        self.read_again()?;
        let members = self.trace_members(&id);
        anyhow::ensure!(!members.is_empty(), "Trace frame could not be read");
        if let Some(pos) = pos {
            let units = self.px_to_units();
            // Keep the original sewing slot even when explicit order tokens
            // put the new elements at the end of the SVG's sewing order.
            let moved: HashSet<_> = members.iter().map(|&i| self.shapes[i].uid).collect();
            let (mut new, mut rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.shapes)
                .into_iter()
                .partition(|s| moved.contains(&s.uid));
            let parents = self.parent_transforms(
                &elements_by_id(&svg::parse_xml(&self.xml)?),
                std::slice::from_ref(&id),
            )?;
            let placement = affine_mul(units, affine_mul(parents[&id], matrix));
            // The frame's turn and stretch, without the square's aspect.
            let mut m = placement;
            m[0] /= w;
            m[1] /= w;
            m[2] /= h;
            m[3] /= h;
            if !crosses.is_empty() {
                new.sort_by_key(|s| crosses.get(&s.paint).map_or(usize::MAX, |(i, _)| *i));
            }
            for s in &mut new {
                s.params.turn_grid(m);
                if s.photo.is_none()
                    && let Some(&color) = recolored.get(&s.paint)
                {
                    s.color = color;
                }
                if s.params.kind == Some(Kind::Cross)
                    && let Some((_, old)) = crosses.get(&s.paint)
                {
                    let p = &mut s.params;
                    p.stop = old.stop;
                    p.piece_stop = old.piece_stop;
                    p.trim = old.trim;
                    p.trim_before = old.trim_before;
                    p.join = old.join;
                    p.via = old.via.clone();
                    p.agent_set = old.agent_set;
                    p.keep = old.keep;
                    p.lock = old.lock;
                    p.hide = old.hide;
                } else if let Some((lock, hide)) = flags {
                    s.params.lock = lock;
                    s.params.hide = hide;
                }
                if matches!(s.geometry, Geometry::Fill { .. })
                    && s.params.kind.unwrap_or(Kind::Fill) == Kind::Fill
                {
                    s.params.angle = Some(edit::turned_angle(s.params.fill_angle(), m));
                }
            }
            let pos = pos.min(rest.len());
            rest.splice(pos..pos, new);
            self.shapes = rest;
        }
        let members = self.trace_members(&id);
        let leave: HashSet<usize> = members
            .iter()
            .filter(|&&i| !off.is_empty() && (all_off || off.contains(&self.shapes[i].paint)))
            .filter(|&&i| self.background_linked(i) == Some(true))
            .map(|&i| self.shapes[i].uid)
            .collect();
        if leave.is_empty() {
            return Ok(members);
        }
        self.write_background_links(leave, false)?;
        Ok(self.trace_members(&id))
    }

    /// The link keys ([`around::KEY`]) for the elements a trace is made of
    /// now (`within`) from those it was made of (`previous`), so that what's
    /// around it stays around it: each has those of the same thread's. A
    /// thread there wasn't has all of them, if all of the trace was linked
    /// or none of its threads is left. (But for those of an object the
    /// Background isn't cut out round, which would have it left out too.)
    fn keys_passed<'a, 'x>(
        &self,
        previous: &[usize],
        by_id: &HashMap<&str, roxmltree::Node<'a, 'x>>,
        within: &[(&Shape, roxmltree::Node<'a, 'x>)],
    ) -> Vec<(roxmltree::Node<'a, 'x>, String)> {
        let had: Vec<([u8; 3], bool, &str)> = previous
            .iter()
            .map(|&i| {
                let s = &self.shapes[i];
                let keys = by_id.get(s.id.as_str()).and_then(|n| n.attribute(around::KEY)).unwrap_or("");
                (s.paint, self.off_background(i), keys)
            })
            .collect();
        if had.iter().all(|(_, _, keys)| keys.is_empty()) {
            return Vec::new();
        }
        let joined = |of: &dyn Fn([u8; 3]) -> bool| {
            let all_off = had.iter().filter(|(paint, ..)| of(*paint)).all(|(_, off, _)| *off);
            let mut out: Vec<&str> = Vec::new();
            for (_, _, keys) in had.iter().filter(|(paint, off, _)| of(*paint) && *off == all_off) {
                for key in keys.split_whitespace() {
                    if !out.contains(&key) {
                        out.push(key);
                    }
                }
            }
            out.join(" ")
        };
        let known = |paint: [u8; 3]| had.iter().any(|(was, ..)| *was == paint);
        let spread = had.iter().all(|(_, _, keys)| !keys.is_empty()) || !within.iter().any(|(s, _)| known(s.paint));
        let mut seen = HashSet::new();
        within
            .iter()
            .filter(|(_, node)| seen.insert(node.id()))
            .filter_map(|&(s, node)| {
                let keys = match known(s.paint) {
                    true => joined(&|paint| paint == s.paint),
                    false if spread => joined(&|_| true),
                    false => return None,
                };
                (!keys.is_empty()).then_some((node, keys))
            })
            .collect()
    }

    pub(super) fn detach_trace(&mut self, id: &str) -> Result<()> {
        let xml = svg::parse_xml(&self.xml)?;
        let g = elements_by_id(&xml)
            .get(id)
            .copied()
            .context("Trace not found")?;
        let edits: Vec<_> = [SOURCE, MASK, SETTINGS]
            .into_iter()
            .filter_map(|key| Some((g.attribute_node(key)?.range(), String::new())))
            .collect();
        self.xml = apply_edits(&self.xml, edits);
        self.traces.remove(id);
        self.rev = next_rev();
        Ok(())
    }

    /// Shapes become ordinary paths, each on its own: the trace's frame
    /// isn't left as a group a click would select all of. A photo becomes
    /// editable needle points.
    pub fn convert_trace(&mut self, id: &str) -> Result<Vec<usize>> {
        let members = self.trace_members(id);
        let first = *members.first().context("No trace selected")?;
        if self.shapes[first].photo.is_some() {
            return Ok(vec![self.photo_to_manual(first)?]);
        }
        let uids: Vec<usize> = members.iter().map(|&i| self.shapes[i].uid).collect();
        self.detach_trace(id)?;
        // Out into the group the trace is in, if any.
        let groups = &self.shapes[first].groups;
        let outer = groups.iter().position(|g| g == id).and_then(|at| Some(groups[..at].last()?.clone()));
        self.regroup(&members, outer.as_deref())?;
        Ok((0..self.shapes.len()).filter(|&i| uids.contains(&self.shapes[i].uid)).collect())
    }
}

#[cfg(test)]
#[path = "trace_fixture.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{P, rotate_about, scale_about, translation};

    use super::fixture::{ART, add};

    /// The Knife and the Eraser cut what's beside a live trace and leave
    /// the trace whole; over nothing else, they say to convert it.
    #[test]
    fn cutting_across_a_live_trace_keeps_it() {
        let mut d = Document::empty();
        let traced = add(&mut d, None);
        let trace = d.trace_id(traced[0]).unwrap().to_string();
        let b = svg::shapes_bounds(&d.shapes);
        let y = b.center().y;
        let all = |d: &Document| (0..d.shapes.len()).collect::<Vec<_>>();
        let cut = [P::new(b.min.x - 20., y), P::new(b.max.x + 20., y)];
        let band = |a: P, b: P| vec![vec![a, P::new(b.x, a.y), b, P::new(a.x, b.y)]];
        let rub = band(P::new(b.min.x - 20., y - 10.), P::new(b.max.x + 20., y + 10.));
        d.sync().unwrap();
        let xml = d.xml.clone();
        let e = d.knife(&all(&d), &cut).unwrap_err().to_string();
        assert!(e.contains("Convert the trace"), "{e}");
        let e = d.erase(&all(&d), &rub, &|_| true, 1.).unwrap_err().to_string();
        assert!(e.contains("Convert the trace"), "{e}");
        assert_eq!((d.trace_members(&trace).len(), &d.xml), (2, &xml));
        // A cut clear of the trace says nothing of it.
        let off = [P::new(b.min.x, b.max.y + 90.), P::new(b.max.x, b.max.y + 90.)];
        assert!(!d.knife(&all(&d), &off).unwrap_err().to_string().contains("trace"));
        // Another shape under the same strokes is cut and rubbed out.
        for knife in [true, false] {
            let mut d = d.clone();
            let square = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10mm" height="10mm" viewBox="0 0 10 10"><path id="sq" fill="#0000ff" d="M0 0H10V10H0Z"/></svg>"##;
            let place = crate::document::Placement { center_mm: Some((b.center().x / 10., y / 10.)), ..Default::default() };
            d.add_svg(square, place).unwrap();
            if knife {
                assert_eq!(d.knife(&all(&d), &cut).unwrap().len(), 2);
            } else {
                assert_eq!(d.erase(&all(&d), &rub, &|_| true, 1.).unwrap().changed, 1);
            }
            assert_eq!(d.trace_members(&trace).len(), 2, "knife {knife}");
            assert_eq!(d.shapes.len(), 4, "knife {knife}");
        }
    }

    #[test]
    fn live_trace_moves_as_one_and_replaces_in_place() {
        let mut d = Document::empty();
        let indices = add(&mut d, None);
        assert_eq!(indices.len(), 2);
        let g = d.trace_id(indices[0]).unwrap().to_string();
        assert!(
            d.edit_path(0).is_err() && d.stitches_editable(1).is_err() && d.ungroup(&[0]).is_err()
        );
        d.transform(
            &[1],
            affine_mul(
                translation(P::new(50., 20.)),
                affine_mul(
                    rotate_about(P::default(), 34.),
                    scale_about(P::default(), 1.5, 0.75),
                ),
            ),
        )
        .unwrap();
        let before = svg::shapes_bounds(&d.shapes);
        add(&mut d, Some(&g));
        let after = svg::shapes_bounds(&d.shapes);
        assert!(
            (before.min - after.min).len() < 0.1 && (before.max - after.max).len() < 0.1,
            "{before:?} {after:?}"
        );
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "again", None).unwrap();
        let reopened = svg::shapes_bounds(&d.shapes);
        assert!(
            (before.center() - reopened.center()).len() < 0.1,
            "{before:?} {reopened:?}"
        );
        assert_eq!(d.saved_trace(&g).unwrap().settings, "v=1");
        assert_eq!(d.trace_members(&g).len(), 2);
        let copy = d.duplicate(&[0], P::new(100., 0.)).unwrap();
        assert_eq!(copy.len(), 2);
        let other = d.trace_id(copy[0]).unwrap().to_string();
        assert_ne!(g, other);
        assert_eq!(d.to_svg().unwrap().matches("data:image/png").count(), 2);
        d.convert_trace(&g).unwrap();
        assert!(d.edit_path(0).is_ok());
        assert!(d.to_svg().unwrap().contains("data:image/png"));
        let mut kept = 0;
        d.recovery_with_sources(|_| kept += 1).unwrap();
        assert_eq!(kept, 2);
        d.delete(d.trace_members(&other)[0]).unwrap();
        let xml = d
            .recovery_with_sources(|_| panic!("unused picture"))
            .unwrap();
        assert!(!xml.contains("zigzag-session:"));
        assert_eq!(d.shapes.len(), 2);
        assert!(!d.to_svg().unwrap().contains("data:image/png"));
    }
    #[test]
    fn recovery_restores_trace_protection_and_editability() {
        let mut d = Document::empty();
        add(&mut d, None);
        let id = d.trace_id(0).unwrap().to_owned();
        let xml = d.to_recovery_svg().unwrap();
        let mut r = Document::from_svg(&xml, "session", None).unwrap();
        assert!(r.trace_id(0).is_none());
        r.resolve_recovery_sources(|key| {
            Ok(d.references
                .iter()
                .find(|s| s.key() == key)
                .unwrap()
                .source
                .clone())
        })
        .unwrap();
        assert_eq!(r.trace_id(1), Some(id.as_str()));
        assert_eq!(
            r.saved_trace(&id).unwrap().mask,
            d.saved_trace(&id).unwrap().mask
        );
        assert!(r.edit_path(0).is_err());
        assert!(r.stitches_editable(1).is_err());
        add(&mut r, Some(&id));
        r.delete(1).unwrap();
        assert!(r.shapes.is_empty());
    }

    #[test]
    fn conversion_keeps_the_hoop_origin_and_guide_positions() {
        let mut d = Document::empty();
        add(&mut d, None);
        let id = d.trace_id(0).unwrap().to_owned();
        let at = P::new(120., 45.);
        d.transform(&[0], translation(at)).unwrap();
        d.settings.guides.push(Guide {
            origin: at,
            angle: 90.,
        });
        for converted in [false, true] {
            if converted {
                d.convert_trace(&id).unwrap();
                let recovery = d
                    .recovery_with_sources(|_| panic!("converted source"))
                    .unwrap();
                assert!(!recovery.contains("zigzag-session:"));
            }
            let svg = d.to_svg().unwrap();
            assert_eq!(svg.contains(SOURCE), !converted);
            d = Document::from_svg(&svg, "saved", None).unwrap();
            assert!((svg::shapes_bounds(&d.shapes).center() - at).len() < 0.1);
            assert_eq!(d.settings.guides[0].origin, at);
        }
    }

    fn retrace(d: &mut Document, art: &str, id: Option<&str>) -> Vec<usize> {
        let added = d.add_svg(art, Default::default()).unwrap();
        let saved = SavedTrace {
            original: "data:image/png;base64,YQ==".into(),
            mask: None,
            settings: "v=1".into(),
        };
        d.keep_trace(&added, saved, id).unwrap()
    }

    /// More or less of the picture sewn, the rest stays where it was, moved
    /// and grown as it's been.
    #[test]
    fn a_retrace_with_more_of_the_picture_leaves_the_rest_where_it_is() {
        // A square 10 x 10 mm in the middle of a picture of 40 x 20, and
        // that with another in its top left corner.
        let one = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><path id="a" fill="#ff0000" d="M15 5H25V15H15Z"/></svg>"##;
        let two = one.replace("</svg>", r##"<path id="b" fill="#0000ff" d="M0 0H5V5H0Z"/></svg>"##);
        let saved = || SavedTrace { original: "data:image/png;base64,YQ==".into(), mask: None, settings: "v=1".into() };
        let mut d = Document::empty();
        let added = d.add_svg(one, Default::default()).unwrap();
        d.keep_trace_of(&added, [0.375, 0.25, 0.625, 0.75], saved(), None).unwrap();
        d.transform(&[0], crate::geom::scale_about(P::new(30., 10.), 1.5, 1.5)).unwrap();
        let id = d.trace_id(0).unwrap().to_string();
        assert!((d.trace_scale(&id).unwrap() - 1.5).abs() < 1e-3);
        let red = |d: &Document| {
            let red = d.shapes.iter().find(|s| s.color == [255, 0, 0]).unwrap();
            svg::shapes_bounds(std::slice::from_ref(red))
        };
        let was = red(&d);
        for (art, part) in [(two.as_str(), [0., 0., 0.625, 0.75]), (one, [0.375, 0.25, 0.625, 0.75])] {
            let added = d.add_svg(art, Default::default()).unwrap();
            d.keep_trace_of(&added, part, saved(), Some(&id)).unwrap();
            let now = red(&d);
            assert!(now.min.dist(was.min) < 0.1 && now.max.dist(was.max) < 0.1, "{was:?} {now:?}");
            assert!((d.trace_scale(&id).unwrap() - 1.5).abs() < 1e-3);
        }
    }

    /// What's around a trace, and whether the Background is cut out round
    /// it, stay as they were when it's traced again: in the same threads,
    /// in others, or with some of each.
    #[test]
    fn a_retrace_keeps_its_surround_and_its_place_on_the_background() {
        let reds = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><path id="a" fill="#ff0000" d="M0 0H20V20H0Z"/><path id="b" fill="#0000ff" d="M20 0H30V20H20Z"/><path id="c" fill="#222222" d="M30 0H40V20H30Z"/></svg>"##;
        let other = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><path id="a" fill="#0000ff" d="M0 0H40V20H0Z"/></svg>"##;
        for art in [ART, reds, other] {
            for off in [false, true] {
                let mut d = Document::empty();
                let members = add(&mut d, None);
                let id = d.trace_id(members[0]).unwrap().to_string();
                let around = d.add_shape_around(&members, 30., None, None).unwrap();
                let around = d.shapes[around].uid;
                d.add_background(50., 30.).unwrap();
                if off {
                    d.link_to_background(&d.trace_members(&id), false).unwrap();
                }
                let new = retrace(&mut d, art, Some(&id));
                d.follow_links().unwrap();
                let at = d.shapes.iter().position(|s| s.uid == around).unwrap();
                assert_eq!(d.linked_to(&[at]), [(at, new.clone())]);
                assert!(new.iter().all(|&i| d.background_linked(i) == Some(!off)), "{off} {art}");
                assert_eq!(d.background_linked(at), Some(true));
            }
        }
        // One of its threads left out of the Background: only that one is.
        let mut d = Document::empty();
        let members = add(&mut d, None);
        let id = d.trace_id(members[0]).unwrap().to_string();
        d.add_shape_around(&members, 30., None, None).unwrap();
        d.add_background(50., 30.).unwrap();
        d.set_background_linked(d.trace_members(&id)[0], false).unwrap();
        let new = retrace(&mut d, reds, Some(&id));
        let on: Vec<_> = new.iter().map(|&i| (d.shapes[i].paint, d.background_linked(i))).collect();
        assert_eq!(on, [([255, 0, 0], Some(false)), ([0, 0, 255], Some(true)), ([0x22; 3], Some(true))]);
    }

    #[test]
    fn a_retrace_of_another_shape_keeps_its_scale() {
        // The left half of ART: 20 x 20 mm of its 40 x 20.
        let half = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><path id="a" fill="#ff0000" d="M0 0H20V20H0Z"/></svg>"##;
        let mut d = Document::empty();
        add(&mut d, None);
        let id = d.trace_id(0).unwrap().to_owned();
        let size = |d: &Document| {
            let b = svg::shapes_bounds(&d.shapes);
            (b.width().round(), b.height().round(), b.center())
        };
        d.transform(&[0], scale_about(P::default(), 1.5, 1.5)).unwrap();
        d.transform(&[0], translation(P::new(70., -40.))).unwrap();
        let center = size(&d).2;
        for (art, w) in [(half, 300.), (ART, 600.)] {
            retrace(&mut d, art, Some(&id));
            let now = size(&d);
            assert_eq!((now.0, now.1), (w, 300.));
            assert!((now.2 - center).len() < 0.2, "{now:?}");
            d = Document::from_svg(&d.to_svg().unwrap(), "again", None).unwrap();
            assert!((size(&d).2 - center).len() < 0.2);
        }
        // Turned a quarter, it's the other side that halves.
        d.transform(&[0], rotate_about(center, 90.)).unwrap();
        retrace(&mut d, half, Some(&id));
        assert_eq!((size(&d).0, size(&d).1), (300., 300.));
    }

    #[test]
    fn threads_changed_on_a_trace_survive_a_retrace_and_a_save() {
        let mut d = Document::empty();
        add(&mut d, None);
        let id = d.trace_id(0).unwrap().to_owned();
        d.shapes[0].color = [1, 2, 3];
        add(&mut d, Some(&id));
        let d = Document::from_svg(&d.to_svg().unwrap(), "again", None).unwrap();
        assert_eq!(d.shapes[0].color, [1, 2, 3]);
        assert_eq!(d.shapes[1].color, d.shapes[1].paint);
    }

    #[test]
    fn a_trace_added_to_a_reopened_design_leaves_it_where_it_was() {
        let mut d = Document::empty();
        d.add_svg(ART, Default::default()).unwrap();
        d.transform(&[0, 1], translation(P::new(300., 80.))).unwrap();
        // Saved by a version that didn't say where, it's in the middle.
        let saved = d.to_svg().unwrap().replace(HOOP_ORIGIN, "data-other");
        let mut d = Document::from_svg(&saved, "a", None).unwrap();
        assert!(svg::shapes_bounds(&d.shapes).center().len() < 1.0);
        let left = |d: &Document| svg::shapes_bounds(&d.shapes[..1]).min;
        let at = left(&d);
        d.settings.guides.push(Guide { origin: at, angle: 90. });
        add(&mut d, None);
        for step in 0..4 {
            d = Document::from_svg(&d.to_svg().unwrap(), "b", None).unwrap();
            assert!((left(&d) - at).len() < 0.2, "step {step}: {:?} {at:?}", left(&d));
            assert_eq!(d.settings.guides[0].origin, at);
            match step {
                // (Another hoop, then the trace converted.)
                0 => d.settings.hoop = (200., 300.),
                1 => drop(d.convert_trace("Trace-1").or_else(|_| {
                    let id = (0..d.shapes.len()).find_map(|i| d.trace_id(i).map(str::to_owned)).unwrap();
                    d.convert_trace(&id)
                }).unwrap()),
                _ => {}
            }
        }
    }

    #[test]
    fn a_trace_is_grouped_and_ungrouped_whole() {
        let mut d = Document::empty();
        d.add_svg(ART, Default::default()).unwrap();
        d.transform(&[0, 1], translation(P::new(0., 400.))).unwrap();
        let t = add(&mut d, None)[0];
        let trace = d.trace_id(t).unwrap().to_owned();
        let before: Vec<_> = d.shapes.iter().map(|s| svg::shapes_bounds(std::slice::from_ref(s)).center()).collect();
        // One of its paths named: the trace goes in whole.
        let g = d.group(&[0, t]).unwrap();
        let inside = |d: &Document, g: &str| d.shapes.iter().filter(|s| s.groups.iter().any(|x| x == g)).count();
        assert_eq!(inside(&d, &g), 3);
        assert_eq!(d.trace_members(&trace).len(), 2);
        let mut d = Document::from_svg(&d.to_svg().unwrap(), "g", None).unwrap();
        assert_eq!(d.trace_members(&trace).len(), 2);
        let t = d.trace_members(&trace)[0];
        // Nothing goes into a trace, and it stays where it is in its group.
        assert!(d.regroup(&[0], Some(&trace)).is_err());
        add(&mut d, Some(&trace));
        for (s, was) in d.shapes.iter().zip(&before) {
            assert!((svg::shapes_bounds(std::slice::from_ref(s)).center() - *was).len() < 0.2);
        }
        assert_eq!(d.ungroup(&[t]).unwrap(), 2);
        assert_eq!(inside(&d, &g), 1);
        assert_eq!(d.trace_members(&trace).len(), 2);
        assert!(d.ungroup(&[t]).is_err(), "its own paths stay together");
        // A trace alone in a group of its own.
        let own = d.group(&[t]).unwrap();
        assert_eq!(inside(&d, &own), 2);
        assert_eq!(d.trace_id(t), Some(trace.as_str()));
    }

    #[test]
    fn converted_parts_stand_alone_where_they_were() {
        let mut d = Document::empty();
        let before = d.add_svg(ART, Default::default()).unwrap();
        add(&mut d, None);
        let all: Vec<usize> = d.trace_members(d.trace_id(before.len()).unwrap());
        d.transform(&all, affine_mul(translation(P::new(70., -30.)), rotate_about(P::default(), 20.))).unwrap();
        let look = |d: &Document| -> Vec<_> {
            d.shapes.iter().map(|s| (s.uid, s.color, svg::shapes_bounds(std::slice::from_ref(s)))).collect()
        };
        let was = look(&d);
        let id = d.trace_id(all[0]).unwrap().to_owned();
        assert_eq!(d.convert_trace(&id).unwrap(), all);
        let check = |now: Vec<(usize, [u8; 3], crate::geom::Bounds)>, uids: bool| {
            assert_eq!(now.len(), was.len());
            for (a, b) in was.iter().zip(&now) {
                assert!(a.1 == b.1 && (!uids || a.0 == b.0), "sewn in the same order");
                assert!((a.2.min - b.2.min).len() < 0.1 && (a.2.max - b.2.max).len() < 0.1);
            }
        };
        check(look(&d), true);
        assert!(all.iter().all(|&i| !d.shapes[i].groups.contains(&id)), "no group of them all");
        check(look(&Document::from_svg(&d.to_svg().unwrap(), "again", None).unwrap()), false);
    }
}
