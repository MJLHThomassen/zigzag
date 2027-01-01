//! Ink/Stitch's stitch settings on an SVG's lines: how a line is sewn
//! (each node a needle point, a running stitch, a zigzag), its stitch
//! length and its passes, as Ink/Stitch writes them in its own attributes.
//!
//! They sit under ZigZag's own settings: what an element's id says wins,
//! since ZigZag writes its settings there when it saves (and leaves
//! Ink/Stitch's attributes as they were).

use crate::params::Params;
use std::collections::HashMap;

/// Ink/Stitch's namespace.
const NS: &str = "http://inkstitch.org/namespace";

/// Once a run setting has been cleared, the id contains the complete
/// ZigZag run settings. Missing values now mean the fabric defaults.
pub(crate) const RUN_DEFAULTS: &str = "data-zigzag-run-defaults";

pub(crate) fn needs_run_defaults(n: roxmltree::Node, current: &Params) -> bool {
    if n.has_attribute(RUN_DEFAULTS)
        || !(current.len.is_none() && n.has_attribute((NS, "running_stitch_length_mm"))
            || current.repeats.is_none() && n.has_attribute((NS, "repeats"))
            || current.bean.is_none() && n.has_attribute((NS, "bean_stitch_repeats")))
    {
        return false;
    }
    let ink = stroke_params(|name| n.attribute((NS, name)));
    (current.len.is_none() && ink.len.is_some())
        || (current.repeats.is_none() && ink.repeats.is_some())
        || (current.bean.is_none() && ink.bean.is_some())
}

/// The settings Ink/Stitch gives each element's line, by element id: only
/// elements it says something about that ZigZag reads.
///
/// Its bean stitch only in a file ZigZag hasn't saved: one saved before it
/// read them sews as it did then, and one saved since says it in the ids.
pub(super) fn stroke_settings(doc: &roxmltree::Document) -> HashMap<String, Params> {
    use crate::document::{OLD_SETTINGS_ATTR, SETTINGS_ATTR};
    let saved = [SETTINGS_ATTR, OLD_SETTINGS_ATTR].iter().any(|&a| doc.root_element().has_attribute(a));
    doc.descendants()
        .filter(|n| n.is_element())
        .filter_map(|n| {
            let id = n.attribute("id")?;
            if !n.attributes().any(|a| a.namespace() == Some(NS)) {
                return None;
            }
            let mut p = stroke_params(|name| n.attribute((NS, name)));
            if n.has_attribute(RUN_DEFAULTS) {
                p.len = None;
                p.repeats = None;
            }
            if saved || n.has_attribute(RUN_DEFAULTS) {
                p.bean = None;
            }
            (p != Params::default()).then(|| (id.to_string(), p))
        })
        .collect()
}

/// One element's line settings, `attr` giving its Ink/Stitch attributes.
fn stroke_params<'a>(attr: impl Fn(&str) -> Option<&'a str>) -> Params {
    let yes = |name: &str| attr(name).is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    let mut tokens: Vec<String> = Vec::new();
    // `manual_stitch="true"` is how Ink/Stitch before 3.0 said it.
    let method = attr("stroke_method").map(str::trim);
    let manual = method == Some("manual_stitch") || yes("manual_stitch");
    if manual {
        // Each node is a needle point: nothing else applies.
        tokens.push("manual".into());
    } else if yes("satin_column") && method == Some("ripple_stitch") {
        // A converted ripple can retain its old stroke method. The rungs
        // of a satin column control direction and are never sewn as lines.
        tokens.push("satin".into());
    } else if !yes("satin_column") {
        match method {
            Some("ripple_stitch") => {
                tokens.push("ripple".into());
                if let Some(n) = number(attr("line_count")) {
                    tokens.push(format!("ripplerows={}", n.round()));
                }
                if yes("reverse") { tokens.push("ripplereverse=1".into()); }
            }
            Some("running_stitch") => tokens.push("run".into()),
            // A zigzag the width of the line: ZigZag's satin along it.
            Some("zigzag_stitch") => tokens.push("satin".into()),
            _ => {}
        }
        if let Some(mm) = number(attr("running_stitch_length_mm")) {
            tokens.push(format!("l={mm}"));
        }
        // Ink/Stitch's passes: 1 there, 2 there and back, 3 a triple run.
        if let Some(n) = number(attr("repeats")) {
            tokens.push(format!("r={}", n.round()));
        }
        // Its bean stitch: how many more times it goes back and forth over
        // each stitch, in turn, so 0 1 is once, then three times.
        if let Some(bean) = attr("bean_stitch_repeats").and_then(bean) {
            tokens.push(format!("bean={bean}"));
        }
    }
    Params::parse(&tokens.join(" "))
}

/// Ink/Stitch's bean stitch repeats as ZigZag's: none where there are none.
fn bean(repeats: &str) -> Option<String> {
    let each: Vec<u32> = repeats
        .split([' ', ','])
        .filter(|n| !n.is_empty())
        .map(|n| n.parse::<u32>().ok().map(|n| n.saturating_mul(2).saturating_add(1).min(crate::params::MAX_BEAN_COUNT)))
        .collect::<Option<_>>()?;
    each.iter().any(|&n| n > 1).then(|| each.iter().map(u32::to_string).collect::<Vec<_>>().join("+"))
}

fn number(v: Option<&str>) -> Option<f64> {
    v?.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::Kind;

    fn settings(attrs: &str) -> Params {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkstitch="{NS}"><path id="p" d="M0 0 L10 0" {attrs}/></svg>"#
        );
        let doc = roxmltree::Document::parse(&svg).unwrap();
        stroke_settings(&doc).remove("p").unwrap_or_default()
    }

    #[test]
    fn manual_stitch_either_way_it_is_written() {
        assert_eq!(settings(r#"inkstitch:stroke_method="manual_stitch""#).kind, Some(Kind::Manual));
        assert_eq!(settings(r#"inkstitch:manual_stitch="True""#).kind, Some(Kind::Manual));
        // Its run length is for a running stitch: not a manual one's.
        let p = settings(
            r#"inkstitch:stroke_method="manual_stitch" inkstitch:running_stitch_length_mm="1.5""#,
        );
        assert_eq!(p.len, None);
    }

    #[test]
    fn a_running_stitch_keeps_its_length_and_passes() {
        let p = settings(
            r#"inkstitch:stroke_method="running_stitch" inkstitch:running_stitch_length_mm="4" inkstitch:repeats="3""#,
        );
        assert_eq!((p.kind, p.len, p.repeats), (Some(Kind::Run), Some(4.0), Some(3)));
        // A length alone leaves the stitch type to the line.
        let p = settings(r#"inkstitch:running_stitch_length_mm="1.5""#);
        assert_eq!((p.kind, p.len), (None, Some(1.5)));
    }

    #[test]
    fn a_bean_stitch_counts_every_time_a_stitch_is_sewn() {
        let of = |v: &str| settings(&format!(r#"inkstitch:stroke_method="running_stitch" inkstitch:bean_stitch_repeats="{v}""#)).bean;
        assert_eq!(of("1"), Some(vec![3]));
        assert_eq!(of("0 0 1 0 0 2"), Some(vec![1, 1, 3, 1, 1, 5]));
        assert_eq!(of("0"), None);
        assert_eq!(of("some"), None);
    }

    #[test]
    fn a_design_already_saved_keeps_its_stitches() {
        use crate::document::Document;
        let svg = |root: &str, id: &str| format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkstitch="{NS}" width="60mm" height="20mm" viewBox="0 0 60 20" {root}><path id="{id}" fill="none" stroke="#00d66c" inkstitch:stroke_method="running_stitch" inkstitch:running_stitch_length_mm="3" inkstitch:bean_stitch_repeats="1" d="M5 5H50"/></svg>"##
        );
        let read = |xml: &str| Document::from_svg(xml, "run", None).unwrap();
        let sewn = |d: &Document| d.plan().blocks.iter().flat_map(|b| &b.runs).map(|r| r.pts.len()).sum::<usize>();
        let again = |d: &Document| read(&d.to_svg().unwrap());

        // Straight from Ink/Stitch: its bean stitch, saved as ZigZag's own.
        let new = read(&svg("", "line"));
        assert_eq!(new.shapes[0].params.bean, Some(vec![3]));
        let back = again(&new);
        assert_eq!((&back.shapes[0].params.bean, sewn(&back)), (&Some(vec![3]), sewn(&new)));
        // Turned off, it stays off.
        let mut off = read(&svg("", "line"));
        off.shapes[0].params.bean = None;
        assert_eq!(again(&off).shapes[0].params.bean, None);

        // One ZigZag saved before it read them (or Threadline did): as it was.
        for root in [r#"data-zigzag="fabric=standard overlaps=1""#, r#"data-threadline="fabric=standard overlaps=1""#] {
            let mut old = read(&svg(root, "line_run_len=3"));
            assert_eq!((&old.shapes[0].params.bean, old.shapes[0].params.len), (&None, Some(3.0)), "{root}");
            assert_eq!(sewn(&old), sewn(&off));
            assert_eq!(again(&old).shapes[0].params.bean, None);
            // And copied from there into another design.
            let copied = old.copy(&[0]).unwrap();
            assert_eq!(read(&old.fragments_svg(&copied)).shapes[0].params.bean, None, "{root}");
            let mut other = read(&svg("", "other"));
            let at = other.paste(&copied, Default::default()).unwrap();
            assert_eq!(other.shapes[at[0]].params.bean, None, "{root}");
            assert_eq!(other.shapes[1 - at[0]].params.bean, Some(vec![3]), "{root}");
        }
    }

    #[test]
    fn a_satin_column_takes_precedence_over_an_old_ripple_method() {
        let p = settings(r#"inkstitch:satin_column="True" inkstitch:stroke_method="ripple_stitch""#);
        assert_eq!(p.kind, Some(Kind::Satin));
    }

    #[test]
    fn other_namespaces_and_satin_columns_are_left_alone() {
        assert_eq!(settings(r#"stroke_method="manual_stitch""#), Params::default());
        assert_eq!(
            settings(r#"inkstitch:satin_column="true" inkstitch:stroke_method="running_stitch""#),
            Params::default()
        );
    }
}
