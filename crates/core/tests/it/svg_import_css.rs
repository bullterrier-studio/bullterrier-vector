//! `Drawing::from_svg` and a `<style>` sheet: `.class`, `#id` and element selectors, as Illustrator writes them
//! (`.st0{fill:#69B53F;}`). Oracle: `resvg` drawing the same file.

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees;
use bullterrier_vector::{Color, Drawing, Paint, Values};

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn frame(sheet: &str, body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 40" width="60" height="40"><style type="text/css">{sheet}</style>{body}</svg>"#
    )
}

fn fills(text: &str) -> Result<Vec<Paint>, Box<dyn std::error::Error>> {
    Ok(Drawing::from_svg(text)?
        .shapes(&Values::new())?
        .iter()
        .map(|shape| shape.style().fill().clone())
        .collect())
}

#[test]
fn an_illustrator_sheet_of_classes_paints_the_shapes_as_the_file_does() -> Outcome {
    let text = frame(
        "\n\t.st0{fill:#FFFFFF;}\n\t.st1{fill:#69B53F;stroke:#223344;stroke-width:2;}\n\t.st2{fill:#F8F8F8;opacity:0.8}\n",
        r#"<rect width="60" height="40" class="st0"/><circle cx="20" cy="20" r="12" class="st1"/><rect x="30" y="8" width="20" height="24" class="st2 other"/>"#,
    );
    assert!(import_agrees(&text, 180, 120)?.is_close());
    Ok(())
}

#[test]
fn the_cascade_is_inline_style_over_the_sheet_over_an_attribute_and_by_specificity_then_order() -> Outcome {
    let sheet = "rect{fill:#010101} .a{fill:#020202} #x{fill:#030303} .a{fill:#040404} .b, .c {fill:#050505}";
    let body = r##"<rect id="x" class="a" width="1" height="1"/>
        <rect class="a" width="1" height="1"/>
        <rect width="1" height="1"/>
        <rect class="c" width="1" height="1" fill="#ff0000"/>
        <rect id="x" class="a" width="1" height="1" style="fill:#060606"/>
        <rect fill="#070707" width="1" height="1"/>"##;
    let got = fills(&frame(sheet, body))?;
    let want: Vec<Paint> = ["#030303", "#040404", "#010101", "#050505", "#060606", "#010101"]
        .into_iter()
        .map(|hex| Color::parse(hex).map(Paint::from))
        .collect::<Result<_, _>>()?;
    assert_eq!(got, want);
    // the same file in resvg agrees on the first two
    assert!(import_agrees(&frame(sheet, body), 120, 80)?.is_close());
    Ok(())
}

#[test]
fn a_sheet_in_defs_and_in_cdata_is_read() -> Outcome {
    let text = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><defs><style><![CDATA[ .k { fill: #112233 } ]]></style></defs><rect class="k" width="5" height="5"/></svg>"#;
    assert_eq!(fills(text)?, vec![Paint::from(Color::parse("#112233")?)]);
    Ok(())
}

#[test]
fn what_a_sheet_says_that_is_not_read_is_refused_naming_it() -> Outcome {
    for (rule, mentions, sheet) in [
        ("a descendant selector", "g rect", "g rect{fill:#000}"),
        ("a pseudo-class", ":hover", "rect:hover{fill:#000}"),
        ("an at-rule", "@media", "@media print{rect{fill:#000}}"),
        ("an attribute selector", "[fill", "rect[fill]{fill:#000}"),
        ("a property that is not read", "clip-path", ".a{clip-path:url(#c)}"),
    ] {
        let (name, message) = parameter_refusal(Drawing::from_svg(&frame(
            sheet,
            r#"<rect class="a" width="1" height="1"/>"#,
        )))
        .map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(message.contains(mentions), "{rule}: {message:?}");
    }
    Ok(())
}
