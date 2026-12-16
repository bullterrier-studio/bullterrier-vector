//! `Drawing::from_svg` and `fill-rule="evenodd"`: the imported shape fills the region the even-odd rule leaves, so every
//! verb of the library (outputs, `contains`, booleans, hatching) sees it. Oracle: `resvg` drawing the same file, and
//! the region read by hand (a ring is a disc minus its middle).

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees;
use bullterrier_vector::{Drawing, Path, Point, Values};

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn frame(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 40" width="60" height="40">{body}</svg>"#)
}

fn agrees(body: &str) -> Outcome {
    let agreement = import_agrees(&frame(body), 240, 160)?;
    assert!(agreement.is_close(), "{body}: {agreement:?}");
    Ok(())
}

/// Two circles wound the same way, as Figma writes a ring.
const RING: &str = "M20 4 A16 16 0 1 1 19.99 4 Z M20 12 A8 8 0 1 1 19.99 12 Z";

fn path_of(body: &str) -> Result<Path, Box<dyn std::error::Error>> {
    let shapes = Drawing::from_svg(&frame(body))?.shapes(&Values::new())?;
    Ok(shapes.first().ok_or("no shape")?.path().clone())
}

#[test]
fn a_ring_wound_one_way_has_a_hole_where_the_rule_is_evenodd_and_none_where_it_is_not() -> Outcome {
    agrees(&format!(r##"<path d="{RING}" fill="#336699" fill-rule="evenodd"/>"##))?;
    let hole = path_of(&format!(r#"<path d="{RING}" fill-rule="evenodd"/>"#))?;
    let disc = path_of(&format!(r#"<path d="{RING}"/>"#))?;
    let (middle, band) = (Point::new(20.0, 20.0), Point::new(20.0, 7.0));
    assert!(!hole.contains(middle)? && hole.contains(band)?);
    assert!(disc.contains(middle)? && disc.contains(band)?);
    Ok(())
}

#[test]
fn a_contour_inside_a_hole_fills_again_and_a_crossing_one_leaves_a_hole_where_it_overlaps() -> Outcome {
    agrees(&format!(
        r##"<path fill-rule="evenodd" fill="#cc2200" d="{RING} M20 16 L24 20 L20 24 L16 20 Z"/>
        <path fill-rule="evenodd" fill="#003366" d="M44 4 L56 36 L38 14 L50 14 L32 36 Z" transform="translate(4 0) scale(.8)"/>"##
    ))?;
    let nested = path_of(&format!(
        r#"<path fill-rule="evenodd" d="{RING} M20 16 L24 20 L20 24 L16 20 Z"/>"#
    ))?;
    assert!(nested.contains(Point::new(20.0, 20.0))? && !nested.contains(Point::new(20.0, 14.0))?);
    Ok(())
}

#[test]
fn the_rule_comes_from_an_attribute_a_style_or_a_group_and_a_plain_shape_is_unchanged() -> Outcome {
    let ring = |attribute: &str| path_of(&format!(r#"<path d="{RING}" {attribute}/>"#));
    let want = ring(r#"fill-rule="evenodd""#)?;
    assert_eq!(ring(r#"style="fill-rule:evenodd""#)?, want);
    let grouped = path_of(&format!(r#"<g fill-rule="evenodd"><g><path d="{RING}"/></g></g>"#))?;
    assert_eq!(grouped, want);
    let circle = |rule: &str| path_of(&format!(r#"<circle cx="20" cy="20" r="10" {rule}/>"#));
    assert_eq!(circle(r#"fill-rule="evenodd""#)?, circle("")?);
    Ok(())
}

#[test]
fn a_path_the_two_rules_fill_alike_keeps_its_curves() -> Outcome {
    let curve = r#"d="M10 10 C30 0 40 20 30 30 C20 40 0 30 10 10 Z""#;
    assert_eq!(
        path_of(&format!(r#"<path {curve} fill-rule="evenodd"/>"#))?,
        path_of(&format!("<path {curve}/>"))?
    );
    Ok(())
}

#[test]
fn a_rule_that_is_neither_is_refused_naming_it() -> Outcome {
    let (name, message) = parameter_refusal(Drawing::from_svg(&frame(&format!(
        r#"<path d="{RING}" fill-rule="both"/>"#
    ))))?;
    assert_eq!(name, "svg");
    assert!(
        message.contains("fill-rule=\"both\"") && message.contains("evenodd"),
        "{message:?}"
    );
    Ok(())
}
