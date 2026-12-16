//! `Drawing::from_svg` and gradient paints: `fill="url(#g)"` and `stroke="url(#g)"` read from `linearGradient` and
//! `radialGradient` (units, `gradientTransform`, stops by attribute, style or class, `href` chains). Oracle: `resvg`
//! drawing the same file.

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees;
use bullterrier_vector::{Drawing, Paint, Values};

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn frame(body: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 60 40" width="60" height="40">{body}</svg>"##
    )
}

fn agrees(body: &str) -> Outcome {
    let agreement = import_agrees(&frame(body), 240, 160)?;
    assert!(agreement.is_close(), "{body}: {agreement:?}");
    Ok(())
}

const STOPS: &str = r##"<stop offset="0" stop-color="#cc2200"/><stop offset="0.5" stop-color="#ffcc00"/><stop offset="1" stop-color="#003366"/>"##;

#[test]
fn a_linear_gradient_in_user_space_with_a_gradient_transform_paints_as_the_file_does() -> Outcome {
    agrees(&format!(
        r##"<defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="5" y1="5" x2="55" y2="35" gradientTransform="rotate(10 30 20) translate(2 1)">{STOPS}</linearGradient></defs>
        <rect x="4" y="4" width="52" height="32" fill="url(#g)"/>"##
    ))
}

#[test]
fn a_linear_gradient_on_the_bounding_box_follows_a_box_that_is_not_square() -> Outcome {
    // a diagonal vector in box units: the lines of one colour lean as the box stretches them
    agrees(&format!(
        r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">{STOPS}</linearGradient>
        <linearGradient id="h" x1="0%" y1="100%" x2="100%" y2="0%" gradientTransform="skewX(15)">{STOPS}</linearGradient></defs>
        <rect x="2" y="2" width="40" height="12" fill="url(#g)"/><rect x="12" y="18" width="46" height="20" fill="url(#h)"/>"##
    ))
}

#[test]
fn a_gradient_follows_the_transform_of_the_element_that_uses_it() -> Outcome {
    agrees(&format!(
        r##"<defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="40" y2="0">{STOPS}</linearGradient></defs>
        <g transform="translate(10 5) scale(.7 .7) rotate(15)"><rect x="0" y="0" width="40" height="30" fill="url(#g)"/></g>"##
    ))
}

#[test]
fn radial_gradients_in_user_space_and_on_a_square_box_paint_as_the_file_does() -> Outcome {
    agrees(&format!(
        r##"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="20" cy="20" r="18" gradientTransform="translate(6 -2) scale(1.2)">{STOPS}</radialGradient>
        <radialGradient id="h" cx="50%" cy="50%" r="50%">{STOPS}</radialGradient></defs>
        <circle cx="20" cy="20" r="18" fill="url(#g)"/><rect x="40" y="8" width="16" height="16" fill="url(#h)"/>"##
    ))
}

#[test]
fn stops_come_from_the_gradient_an_href_names_as_inkscape_writes_them() -> Outcome {
    agrees(&format!(
        r##"<defs><linearGradient id="stops">{STOPS}</linearGradient>
        <linearGradient id="g" xlink:href="#stops" gradientUnits="userSpaceOnUse" x1="4" y1="0" x2="56" y2="0"/>
        <radialGradient id="r" href="#stops" gradientUnits="userSpaceOnUse" cx="30" cy="30" r="12"/></defs>
        <rect x="4" y="2" width="52" height="16" fill="url(#g)"/><circle cx="30" cy="28" r="10" fill="url(#r)"/>"##
    ))
}

#[test]
fn stop_opacity_style_and_class_stops_and_fill_opacity_fade_the_paint() -> Outcome {
    agrees(
        r##"<style>.s1{stop-color:#2244cc;stop-opacity:.3}</style><defs>
        <linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="60" y2="0">
        <stop offset="0" style="stop-color:#cc2200;stop-opacity:1"/><stop offset="50%" class="s1"/><stop offset="1" stop-color="#00aa44" stop-opacity="0.8"/></linearGradient></defs>
        <rect width="60" height="20" fill="url(#g)"/><rect y="22" width="60" height="16" fill="url(#g)" fill-opacity="0.5"/>"##,
    )
}

#[test]
fn a_gradient_strokes_and_a_single_stop_is_a_colour() -> Outcome {
    agrees(&format!(
        r##"<defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="60" y2="0">{STOPS}</linearGradient>
        <linearGradient id="one"><stop offset="0.3" stop-color="#336699"/></linearGradient></defs>
        <rect x="6" y="6" width="48" height="12" fill="none" stroke="url(#g)" stroke-width="4"/><rect x="6" y="24" width="48" height="10" fill="url(#one)"/>"##
    ))
}

#[test]
fn a_gradient_with_no_extent_is_painted_with_its_last_stop_as_svg_says() -> Outcome {
    // Illustrator writes r="0" for the glow of a logo that is not there
    agrees(&format!(
        r##"<defs><radialGradient id="g" gradientUnits="userSpaceOnUse" cx="20" cy="20" r="0">{STOPS}</radialGradient>
        <linearGradient id="h" gradientUnits="userSpaceOnUse" x1="30" y1="5" x2="30" y2="5">{STOPS}</linearGradient></defs>
        <rect x="2" y="2" width="26" height="30" fill="url(#g)"/><rect x="32" y="2" width="26" height="30" fill="url(#h)"/>"##
    ))
}

#[test]
fn a_gradient_that_is_a_colour_is_that_colour_in_the_drawing() -> Outcome {
    let one = Drawing::from_svg(&frame(
        r##"<linearGradient id="one"><stop offset="0.3" stop-color="#336699"/></linearGradient><rect width="9" height="9" fill="url(#one)"/>"##,
    ))?;
    assert!(matches!(one.shapes(&Values::new())?[0].style().fill(), Paint::Color(_)));
    Ok(())
}

#[test]
fn a_gradient_that_cannot_be_drawn_the_same_is_refused_naming_why() -> Outcome {
    for (rule, mentions, body) in [
        (
            "reflecting",
            "spreadMethod",
            format!(r##"<linearGradient id="g" spreadMethod="reflect">{STOPS}</linearGradient><rect width="9" height="9" fill="url(#g)"/>"##),
        ),
        (
            "a focal point",
            "fx",
            format!(r##"<radialGradient id="g" fx="0.2">{STOPS}</radialGradient><rect width="9" height="9" fill="url(#g)"/>"##),
        ),
        (
            "an ellipse (a box that is not square)",
            "ellipse",
            format!(r##"<radialGradient id="g">{STOPS}</radialGradient><rect width="30" height="9" fill="url(#g)"/>"##),
        ),
        ("a missing gradient", "#nope", r##"<rect width="9" height="9" fill="url(#nope)"/>"##.to_owned()),
        (
            "a pattern",
            "pattern",
            r##"<pattern id="p" width="2" height="2"><rect width="1" height="1"/></pattern><rect width="9" height="9" fill="url(#p)"/>"##.to_owned(),
        ),
        (
            "an href that goes round",
            "itself",
            format!(r##"<linearGradient id="a" href="#b">{STOPS}</linearGradient><linearGradient id="b" href="#a"/><rect width="9" height="9" fill="url(#a)"/>"##),
        ),
        (
            "percent in user space",
            "%",
            format!(r##"<linearGradient id="g" gradientUnits="userSpaceOnUse" x2="50%">{STOPS}</linearGradient><rect width="9" height="9" fill="url(#g)"/>"##),
        ),
    ] {
        let (name, message) =
            parameter_refusal(Drawing::from_svg(&frame(&body))).map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(message.contains(mentions), "{rule}: {message:?}");
    }
    Ok(())
}
