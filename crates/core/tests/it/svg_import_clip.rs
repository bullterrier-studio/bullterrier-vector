//! `Drawing::from_svg` and `clip-path`: a `clipPath` of shapes (and `use`s of them) cuts the element it is on and
//! everything inside it, as Figma's artboard clip and Illustrator's masks of shapes do. Oracle: `resvg` drawing the
//! same file. Each shape is cut on its own, so where shapes overlap along a clip's edge that edge pixel is
//! a little denser than `resvg`'s (the clipped shapes here do not overlap).

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees;
use bullterrier_vector::Drawing;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn frame(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 60 40" width="60" height="40" fill="none">{body}</svg>"#
    )
}

fn agrees(body: &str) -> Outcome {
    let agreement = import_agrees(&frame(body), 240, 160)?;
    assert!(agreement.is_close(), "{body}: {agreement:?}");
    Ok(())
}

#[test]
fn a_frame_clip_as_figma_writes_it_cuts_what_sticks_out() -> Outcome {
    agrees(
        r##"<g clip-path="url(#clip0_1_2)"><rect width="60" height="40" fill="#e8eef4"/>
        <circle cx="52" cy="6" r="14" fill="#cc2200"/><rect x="-8" y="26" width="30" height="20" fill="#003366"/></g>
        <defs><clipPath id="clip0_1_2"><rect width="50" height="34" transform="translate(4 3)" fill="white"/></clipPath></defs>"##,
    )
}

#[test]
fn a_clip_of_shapes_follows_the_transform_where_it_is_used_and_its_own() -> Outcome {
    agrees(
        r##"<defs><clipPath id="c" transform="rotate(10 30 20)"><circle cx="30" cy="20" r="14"/><rect x="2" y="2" width="12" height="12" transform="skewX(10)"/></clipPath></defs>
        <g transform="translate(3 1) scale(.9)" clip-path="url(#c)"><rect width="30" height="40" fill="#336699"/><rect x="30" y="10" width="30" height="30" fill="#ffcc00"/></g>"##,
    )
}

#[test]
fn a_clip_on_a_shape_a_clip_inside_a_clip_and_a_use_in_a_clip_all_cut() -> Outcome {
    agrees(
        r##"<defs><circle id="dot" r="10"/><clipPath id="a"><use href="#dot" x="22" y="20"/><use xlink:href="#dot" x="40" y="20"/></clipPath>
        <clipPath id="b" clip-path="url(#a)"><rect x="0" y="0" width="34" height="40"/></clipPath>
        <linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="60" y2="0"><stop offset="0" stop-color="#cc2200"/><stop offset="1" stop-color="#003366"/></linearGradient></defs>
        <rect width="60" height="40" fill="url(#g)" clip-path="url(#b)"/>"##,
    )
}

#[test]
fn clip_rule_evenodd_leaves_a_hole() -> Outcome {
    agrees(
        r##"<defs><clipPath id="c"><path clip-rule="evenodd" d="M10 4 H50 V36 H10 Z M20 12 H40 V28 H20 Z"/></clipPath></defs>
        <rect width="60" height="40" fill="#336699" clip-path="url(#c)"/>"##,
    )
}

#[test]
fn a_clip_that_cannot_be_read_is_refused_naming_why() -> Outcome {
    for (rule, mentions, body) in [
        (
            "a missing clip",
            "#nope",
            r#"<rect width="9" height="9" clip-path="url(#nope)"/>"#,
        ),
        (
            "units on the box",
            "clipPathUnits",
            r#"<clipPath id="c" clipPathUnits="objectBoundingBox"><rect width=".5" height=".5"/></clipPath><rect width="9" height="9" clip-path="url(#c)"/>"#,
        ),
        (
            "an element that is not a clip path",
            "linearGradient",
            r#"<linearGradient id="c"/><rect width="9" height="9" clip-path="url(#c)"/>"#,
        ),
        (
            "a clip that clips itself in a circle",
            "itself",
            r#"<clipPath id="c" clip-path="url(#c)"><rect width="5" height="5"/></clipPath><rect width="9" height="9" clip-path="url(#c)"/>"#,
        ),
        (
            "a mask, which is still not read",
            "mask",
            r#"<rect width="9" height="9" mask="url(#m)"/>"#,
        ),
    ] {
        let (name, message) =
            parameter_refusal(Drawing::from_svg(&frame(body))).map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(message.contains(mentions), "{rule}: {message:?}");
    }
    Ok(())
}
