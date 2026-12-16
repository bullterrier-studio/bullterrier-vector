//! `Drawing::from_svg` and `<text>`: set in the font the caller gives for its `font-family` (`SvgOptions::font`),
//! refused naming the family when none is given. Oracle: `resvg` drawing the file with the same font.

use crate::common::fonts::{FRAUNCES, fraunces};
use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees_with;
use bullterrier_vector::{Drawing, Select, SvgOptions, Values};
use resvg::usvg;

type Outcome = Result<(), Box<dyn std::error::Error>>;

/// What `resvg` needs to draw text in the test font, and the family name that font has.
fn renderer() -> Result<(usvg::Options<'static>, String), Box<dyn std::error::Error>> {
    let mut render = usvg::Options::default();
    render.fontdb_mut().load_font_data(FRAUNCES.to_vec());
    let family = render
        .fontdb
        .faces()
        .next()
        .and_then(|face| face.families.first().map(|(name, _)| name.clone()))
        .ok_or("the test font has no family name")?;
    Ok((render, family))
}

fn frame(body: &str) -> String {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60" width="120" height="60">{body}</svg>"#)
}

fn agrees(body: &str) -> Outcome {
    let (render, family) = renderer()?;
    let text = frame(&body.replace("FAMILY", &family));
    let options = SvgOptions::new().font(&family, &fraunces()?);
    let agreement = import_agrees_with(&text, &text, &options, &render, 240, 120)?;
    assert!(agreement.is_close(), "{body}: {agreement:?}");
    Ok(())
}

#[test]
fn text_is_set_in_the_font_the_caller_gives_and_looks_as_the_file_does() -> Outcome {
    agrees(r##"<text x="8" y="40" font-family="FAMILY" font-size="36" fill="#223344">FiAV</text>"##)
}

#[test]
fn text_anchor_middle_and_end_set_the_line_about_x() -> Outcome {
    for anchor in ["start", "middle", "end"] {
        agrees(&format!(
            r##"<text x="60" y="40" font-family="FAMILY" font-size="30" text-anchor="{anchor}" fill="#223344">AVe</text>"##
        ))?;
    }
    Ok(())
}

#[test]
fn text_follows_the_transform_and_the_fill_of_its_groups_and_a_tspan_gives_the_position() -> Outcome {
    agrees(
        r##"<g transform="translate(10 4) scale(1.5)" fill="#aa2200" font-family="FAMILY" font-size="20"><text transform="rotate(8 20 24)"><tspan x="4" y="26">Fe</tspan></text></g>"##,
    )
}

#[test]
fn the_first_family_of_a_list_that_the_caller_gave_is_used() -> Outcome {
    agrees(r##"<text x="8" y="40" font-family="'No Such', FAMILY, sans-serif" font-size="30" fill="#000">He</text>"##)
}

#[test]
fn text_keeps_its_id_so_it_is_selected_by_name() -> Outcome {
    let (_, family) = renderer()?;
    let text = frame(&format!(
        r#"<rect id="plate" x="1" y="1" width="20" height="20"/><text id="word" x="8" y="40" font-family="{family}" font-size="30">Fi</text>"#
    ));
    let logo = Drawing::from_svg_with(&text, &SvgOptions::new().font(&family, &fraunces()?))?;
    let word = logo
        .only(Select::new().attribute("id", "word"))
        .shapes(&Values::new())?;
    assert_ne!(word, [] as [bullterrier_vector::Shape; 0]);
    assert_eq!(
        logo.only(Select::new().attribute("id", "plate"))
            .shapes(&Values::new())?
            .len(),
        1
    );
    Ok(())
}

#[test]
fn text_with_no_font_for_its_family_is_refused_naming_the_family() -> Outcome {
    let text = frame(r#"<text x="8" y="40" font-family="Figtree, sans-serif" font-size="30">Quill</text>"#);
    for (rule, outcome) in [
        ("no font given", Drawing::from_svg(&text)),
        (
            "a font for another family",
            Drawing::from_svg_with(&text, &SvgOptions::new().font("Fraunces", &fraunces()?)),
        ),
    ] {
        let (name, message) = parameter_refusal(outcome).map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(
            message.contains("Figtree") && message.contains("font"),
            "{rule}: {message:?}"
        );
    }
    Ok(())
}

#[test]
fn text_that_cannot_be_placed_is_refused_not_misplaced() -> Outcome {
    let options = SvgOptions::new().font("F", &fraunces()?);
    for (rule, mentions, body) in [
        (
            "letter spacing",
            "letter-spacing",
            r#"<text x="1" y="9" font-family="F" font-size="9" letter-spacing="2">A</text>"#,
        ),
        (
            "a list of x",
            "x=",
            r#"<text x="1 5 9" y="9" font-family="F" font-size="9">AVe</text>"#,
        ),
        (
            "a tspan that continues the line",
            "tspan",
            r#"<text x="1" y="9" font-family="F" font-size="9">A<tspan>V</tspan></text>"#,
        ),
        (
            "text on a path",
            "textPath",
            r##"<text font-family="F" font-size="9"><textPath href="#p">A</textPath></text>"##,
        ),
    ] {
        let (name, message) = parameter_refusal(Drawing::from_svg_with(&frame(body), &options))
            .map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(message.contains(mentions), "{rule}: {message:?}");
    }
    Ok(())
}
