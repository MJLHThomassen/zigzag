//! Sample the finished plan, including overlaps, underlay and manual edits.
//! Rebuilding the design from cropped outlines would change all three.
use super::{Block, Design, Run};
use crate::geom::{Bounds, P};

/// The interval on a stitch inside the box. A stitch can cross both sides
/// of the box without either of its needle points falling inside.
fn interval(a: P, b: P, rect: Bounds) -> Option<(f64, f64)> {
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    for (from, to, lo, hi) in [
        (a.x, b.x, rect.min.x, rect.max.x),
        (a.y, b.y, rect.min.y, rect.max.y),
    ] {
        if from == to {
            if from < lo || from > hi {
                return None;
            }
        } else {
            let t = (lo - from) / (to - from);
            let u = (hi - from) / (to - from);
            enter = enter.max(t.min(u));
            leave = leave.min(t.max(u));
            if enter >= leave {
                return None;
            }
        }
    }
    Some((enter, leave))
}

impl Design {
    /// Whole plans tie off before a deliberate jump. Machine files already
    /// contain their locks. A clipped sample can contain both kinds of jump.
    pub(crate) fn tie_before_jump(&self, block: usize, run: usize) -> bool {
        !self.stitch_shapes.is_empty() || self.sample_jump_locks.binary_search(&(block, run)).is_ok()
    }

    /// An export-only stitch plan in the original coordinates. The caller
    /// can center it on the hoop independently of the source document.
    pub fn test_region(&self, rect: Bounds) -> Design {
        let mut out = Design {
            name: self.name.clone(),
            ..Default::default()
        };
        if rect.width() <= 0. || rect.height() <= 0. {
            return out;
        }
        for (index, block) in self.blocks.iter().enumerate() {
            let mut runs: Vec<Run> = Vec::new();
            let mut gap = false;
            for (ri, run) in block.runs.iter().enumerate() {
                let initial_runs = runs.len();
                let mut continuing = false;
                for pair in run.pts.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if a == b {
                        continue;
                    }
                    let Some((start, end)) = interval(a, b, rect) else {
                        continuing = false;
                        gap = true;
                        continue;
                    };
                    let last = if end == 1. { b } else { a.lerp(b, end) };
                    if continuing && start == 0. {
                        runs.last_mut().unwrap().pts.push(last);
                    } else {
                        let first = if start == 0. { a } else { a.lerp(b, start) };
                        // A row that leaves the area and comes back in
                        // beside where it left (up to 1 mm on): one stitch
                        // along the area's edge, as the row's own turn is
                        // one outside it. A jump there would be tied in
                        // at every row, a pile of knots down the edge; a
                        // cut, hundreds of trims in a small fill. Never
                        // stitch across a wider gap.
                        if runs.len() > initial_runs
                            && let Some(run) = runs.last_mut()
                            && run.pts.last().is_some_and(|p| p.dist(first) <= 10.)
                        {
                            if run.pts.last() != Some(&first) {
                                run.pts.push(first);
                            }
                            run.pts.push(last);
                            continuing = end == 1.;
                            gap = !continuing;
                            continue;
                        }
                        let cut = if runs.len() > initial_runs {
                            true
                        } else {
                            !runs.is_empty() && (run.trim_before || gap || start > 0.)
                        };
                        if !cut && initial_runs > 0 && runs.len() == initial_runs
                            && self.tie_before_jump(index, ri)
                        {
                            out.sample_jump_locks.push((out.blocks.len(), runs.len()));
                        }
                        runs.push(Run {
                            pts: vec![first, last],
                            trim_before: cut,
                        });
                    }
                    continuing = end == 1.;
                    gap = !continuing;
                }
            }
            if !runs.is_empty() {
                if let Some(thread) = self.vp3_threads.get(&index) {
                    out.vp3_threads.insert(out.blocks.len(), thread.clone());
                }
                if let Some(&step) = self.applique_steps.get(&index) {
                    out.applique_steps.insert(out.blocks.len(), step);
                }
                out.blocks.push(Block {
                    color: block.color,
                    runs,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_turns_along_its_edge_between_adjacent_clipped_rows() {
        let d = Design {
            blocks: vec![Block {
                color: [0; 3],
                runs: vec![Run {
                    pts: vec![
                        P::new(-20., 0.),
                        P::new(20., 0.),
                        P::new(20., 4.),
                        P::new(-20., 4.),
                    ],
                    trim_before: false,
                }],
            }],
            ..Default::default()
        };
        let sample = d.test_region(Bounds {
            min: P::new(-10., -10.),
            max: P::new(10., 10.),
        });
        // One piece of thread, turning along the area's edge.
        assert_eq!(sample.blocks[0].runs.len(), 1);
        assert_eq!(
            sample.blocks[0].runs[0].pts,
            vec![P::new(-10., 0.), P::new(10., 0.), P::new(10., 4.), P::new(-10., 4.)]
        );
        assert_eq!(sample.trim_count(), 0);
        // And so no lock at each row: the file has the sample's stitches
        // and the locks at its two ends, nothing more.
        let opt = crate::formats::StreamOptions::new(&Default::default(), 121.0);
        let cmds = crate::formats::commands(&sample, &opt);
        let jumps = cmds.iter().filter(|c| c.op == crate::formats::Op::Jump).count();
        assert!(jumps <= 1, "{jumps} jumps");
        assert_eq!(d.test_region(d.bounds()).stitch_count(), d.stitch_count());
    }

    #[test]
    fn region_keeps_overlaps_and_cuts_the_thread_on_reentry() {
        let line = |y| vec![P::new(-250., y), P::new(250., y)];
        let block = |color, pts| Block {
            color,
            runs: vec![Run {
                pts,
                trim_before: false,
            }],
        };
        let d = Design {
            blocks: vec![
                block([1; 3], line(-200.)),
                block([2; 3], line(0.)),
                block(
                    [3; 3],
                    vec![
                        P::new(-20., 0.),
                        P::new(5., 0.),
                        P::new(200., 0.),
                        P::new(200., 200.),
                        P::new(0., 0.),
                    ],
                ),
            ],
            ..Default::default()
        };
        let rect = Bounds {
            min: P::new(-100., -100.),
            max: P::new(100., 100.),
        };
        let mut out = d.test_region(rect);
        assert_eq!(d.bounds().width(), 500.);
        assert_eq!(out.blocks.len(), 2);
        assert_eq!(out.blocks[0].color, [2; 3]);
        assert_eq!(
            out.blocks[0].runs[0].pts,
            vec![P::new(-100., 0.), P::new(100., 0.)]
        );
        let runs = &out.blocks[1].runs;
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].pts[1], P::new(5., 0.));
        assert!(runs[1].trim_before);
        assert_eq!(runs[1].pts[0], P::new(100., 100.));
        out.center();
        for ext in ["pes", "dst", "jef", "vp3"] {
            let bytes = crate::formats::write_format(&out, ext).unwrap();
            let file = crate::formats::read::read_stitch_file(&bytes, ext).unwrap();
            assert!(!file.incomplete, "{ext}");
            assert!(!file.blocks.is_empty(), "{ext}");
        }
    }
}
