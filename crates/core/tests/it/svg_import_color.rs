//! `Drawing::from_svg` and `currentColor`: it is the colour the caller passes (`SvgOptions::color`), or a `color`
//! the file sets. Oracle: `resvg` drawing the file with that `color` written into it.

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees_with;
use bullterrier_vector::{Color, Drawing, Paint, SvgOptions, Values};
use resvg::usvg;

type Outcome = Result<(), Box<dyn std::error::Error>>;

const OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" width="40" height="40""#;

/// A mono logo that paints with `currentColor`: a filled square, a ringed circle.
const BODY: &str = r#"><rect x="3" y="3" width="16" height="16" fill="currentColor"/><circle cx="28" cy="26" r="9" fill="none" stroke="currentColor" stroke-width="3" stroke-opacity="0.5"/></svg>"#;

#[test]
fn current_color_is_the_colour_the_caller_passes() -> Outcome {
    let source = format!("{OPEN}{BODY}");
    let file_with_color = format!(r##"{OPEN} color="#cc2200"{BODY}"##);
    let options = SvgOptions::new().color(Color::parse("#cc2200")?);
    let ours = Drawing::from_svg_with(&source, &options)?;
    let theirs = Drawing::from_svg(&file_with_color)?;
    for (a, b) in ours
        .shapes(&Values::new())?
        .iter()
        .zip(theirs.shapes(&Values::new())?.iter())
    {
        assert_eq!(a.style().fill(), b.style().fill());
        assert_eq!(a.style().stroke(), b.style().stroke());
    }
    let first = ours.shapes(&Values::new())?[0].style().fill().clone();
    assert_eq!(first, Paint::from(Color::parse("#cc2200")?));
    let agreement = import_agrees_with(&source, &file_with_color, &options, &usvg::Options::default(), 80, 80)?;
    assert!(agreement.is_close(), "{agreement:?}");
    Ok(())
}

#[test]
fn a_color_the_file_sets_wins_over_the_one_passed_and_goes_down_groups() -> Outcome {
    let text = format!(
        r##"{OPEN}><g color="#00aa44"><rect x="3" y="3" width="16" height="16" fill="currentColor"/></g><rect x="22" y="22" width="14" height="14" fill="currentColor"/></svg>"##
    );
    let options = SvgOptions::new().color(Color::parse("#112233")?);
    let shapes = Drawing::from_svg_with(&text, &options)?.shapes(&Values::new())?;
    assert_eq!(shapes[0].style().fill(), &Paint::from(Color::parse("#00aa44")?));
    assert_eq!(shapes[1].style().fill(), &Paint::from(Color::parse("#112233")?));
    // a file's own colour needs nothing passed
    let own = Drawing::from_svg(&text.replace("<rect x=\"22\"", "<rect color=\"#ff0000\" x=\"22\""))?;
    assert_eq!(
        own.shapes(&Values::new())?[1].style().fill(),
        &Paint::from(Color::parse("#ff0000")?)
    );
    Ok(())
}

#[test]
fn current_color_with_no_colour_given_is_refused_with_how_to_give_one() -> Outcome {
    let (name, message) = parameter_refusal(Drawing::from_svg(&format!("{OPEN}{BODY}")))?;
    assert_eq!(name, "svg");
    assert!(
        message.contains("currentColor") && message.contains("color"),
        "{message:?}"
    );
    Ok(())
}
