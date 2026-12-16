//! `Drawing::from_svg` and `<use>`: a shape or group written once in `defs` and placed where it is used, with its
//! `x`, `y`, `transform` and the paint it inherits there. Oracle: `resvg` drawing the same file.

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees;
use bullterrier_vector::{Drawing, Select, Values};
use std::fmt::Write;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn frame(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 60 40" width="60" height="40">{body}</svg>"#
    )
}

fn agrees(body: &str) -> Outcome {
    let text = frame(body);
    let agreement = import_agrees(&text, 180, 120)?;
    assert!(agreement.is_close(), "{body}: {agreement:?}");
    Ok(())
}

#[test]
fn a_use_places_a_shape_where_it_is_used_with_x_y_transform_and_the_paint_it_inherits() -> Outcome {
    agrees(
        r##"<defs><rect id="r" width="10" height="6"/><circle id="c" r="4" fill="#cc2200"/></defs>
        <use href="#r" x="4" y="3" fill="#003366"/>
        <use href="#r" x="30" y="20" transform="rotate(20 30 20)" fill="#009944" fill-opacity="0.6"/>
        <g fill="#aa00aa"><use href="#c" x="40" y="10"/><use href="#r" x="2" y="30"/></g>"##,
    )
}

#[test]
fn a_use_of_a_group_and_the_older_xlink_href_work_and_uses_nest() -> Outcome {
    agrees(
        r##"<defs><g id="eye"><circle r="5" fill="#222"/><circle cx="1" r="2" fill="#fff"/></g>
        <g id="pair"><use xlink:href="#eye" x="0" y="0"/><use xlink:href="#eye" x="14" y="0" transform="scale(1.2)"/></g></defs>
        <use xlink:href="#pair" x="10" y="12"/>"##,
    )
}

#[test]
fn what_is_in_defs_is_not_drawn_by_itself() -> Outcome {
    let drawing = Drawing::from_svg(&frame(
        r#"<defs><rect id="r" width="10" height="6"/></defs><rect width="3" height="3"/>"#,
    ))?;
    assert_eq!(drawing.shapes(&Values::new())?.len(), 1);
    Ok(())
}

#[test]
fn a_use_is_a_group_named_by_its_id_so_each_placement_is_selected_by_name() -> Outcome {
    let logo = Drawing::from_svg(&frame(
        r##"<defs><rect id="r" width="10" height="6"/></defs><g id="eyes"><use id="left" href="#r" x="2" y="2"/><use id="right" href="#r" x="20" y="2"/></g>"##,
    ))?;
    let left = logo
        .only(Select::new().attribute("group", "eyes/left"))
        .shapes(&Values::new())?;
    assert_eq!(left.len(), 1);
    assert!((left[0].path().bounds()?.x - 2.0).abs() < 1e-9);
    assert_eq!(
        logo.only(Select::new().attribute("id", "r"))
            .shapes(&Values::new())?
            .len(),
        2
    );
    Ok(())
}

#[test]
fn a_use_that_cannot_be_placed_is_refused_naming_why() -> Outcome {
    for (rule, mentions, body) in [
        ("it refers to itself", "itself", r##"<g id="a"><use href="#a"/></g>"##),
        (
            "two refer to each other",
            "itself",
            r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g><use href="#a"/>"##,
        ),
        ("a missing target", "#nope", r##"<use href="#nope"/>"##),
        ("a file outside", "other.svg", r#"<use href="other.svg#a"/>"#),
        (
            "a symbol",
            "symbol",
            r##"<symbol id="s"><rect width="3" height="3"/></symbol><use href="#s"/>"##,
        ),
    ] {
        let (name, message) =
            parameter_refusal(Drawing::from_svg(&frame(body))).map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(message.contains(mentions), "{rule}: {message:?}");
    }
    Ok(())
}

#[test]
fn a_chain_of_uses_that_doubles_at_each_step_is_refused_by_the_element_limit() -> Outcome {
    let mut groups = String::new();
    for step in 1..=30 {
        let previous = step - 1;
        write!(
            groups,
            r##"<g id="u{step}"><use href="#u{previous}"/><use href="#u{previous}"/></g>"##
        )?;
    }
    let body = format!(r##"<defs><rect id="u0" width="1" height="1"/>{groups}</defs><use href="#u30"/>"##);
    let (_, message) = parameter_refusal(Drawing::from_svg(&frame(&body)))?;
    assert!(message.contains("MAX_SVG_ELEMENTS"), "{message:?}");
    Ok(())
}

#[test]
fn an_opacity_on_a_use_or_a_group_that_draws_one_shape_fades_that_shape() -> Outcome {
    agrees(
        r##"<defs><rect id="r" width="12" height="8" fill="#cc2200"/></defs>
        <rect width="60" height="40" fill="#ffffff"/><use href="#r" x="4" y="4" opacity=".35"/>
        <g opacity=".5"><g><rect x="30" y="10" width="20" height="20" fill="#003366"/></g></g>
        <g style="opacity:.25" transform="translate(2 2)"><use href="#r" x="20" y="28" opacity=".5"/></g>"##,
    )
}

#[test]
fn an_opacity_on_a_group_of_several_shapes_is_refused_since_it_fades_them_as_one_picture() -> Outcome {
    for (rule, body) in [
        (
            "two shapes",
            r#"<g opacity=".5"><rect width="3" height="3"/><rect x="2" width="3" height="3"/></g>"#,
        ),
        (
            "a use of a group",
            r##"<defs><g id="g"><rect width="3" height="3"/><rect x="2" width="3" height="3"/></g></defs><use href="#g" opacity=".5"/>"##,
        ),
    ] {
        let (name, message) =
            parameter_refusal(Drawing::from_svg(&frame(body))).map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(
            message.contains("opacity") && message.contains("one picture"),
            "{rule}: {message:?}"
        );
    }
    Ok(())
}
