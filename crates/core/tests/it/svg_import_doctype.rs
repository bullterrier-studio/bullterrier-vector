//! `Drawing::from_svg` and a `<!DOCTYPE>`: the header Illustrator writes imports, its entities are expanded, and a
//! document whose entities could expand past the document limit is refused before anything is expanded. Oracle:
//! `resvg` drawing the same file.

use crate::common::parameter_refusal;
use crate::common::svg_oracle::import_agrees;
use bullterrier_vector::{Drawing, Paint, Values};

const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>"#;
const PUBLIC: &str =
    r#"<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">"#;
const OPEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 40" width="40" height="40">"#;

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn fills(text: &str) -> Result<Vec<Paint>, Box<dyn std::error::Error>> {
    Ok(Drawing::from_svg(text)?
        .shapes(&Values::new())?
        .iter()
        .map(|shape| shape.style().fill().clone())
        .collect())
}

#[test]
fn an_illustrator_header_with_a_public_doctype_imports_and_looks_as_the_file_does() -> Outcome {
    let text = format!(r##"{XML}{PUBLIC}{OPEN}<rect x="4" y="6" width="30" height="20" fill="#336699"/></svg>"##);
    assert!(import_agrees(&text, 80, 80)?.is_close());
    Ok(())
}

#[test]
fn entities_that_hold_text_are_expanded_where_they_are_used() -> Outcome {
    let declared = format!(
        r#"{XML}<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd" [
    <!ENTITY st0 "fill:#cc2200;">
    <!ENTITY st1 'opacity:.5;fill:#003366;'>
]>{OPEN}<rect x="2" y="2" width="20" height="20" style="&st0;"/><rect x="14" y="14" width="22" height="22" style="&st1;"/></svg>"#
    );
    let spelled = format!(
        r#"{XML}{OPEN}<rect x="2" y="2" width="20" height="20" style="fill:#cc2200;"/><rect x="14" y="14" width="22" height="22" style="opacity:.5;fill:#003366;"/></svg>"#
    );
    assert_eq!(fills(&declared)?, fills(&spelled)?);
    assert!(import_agrees(&declared, 80, 80)?.is_close());
    Ok(())
}

#[test]
fn entities_that_could_expand_past_the_document_limit_are_refused_before_they_are_expanded() -> Outcome {
    let big = "a".repeat(60_000);
    let uses = "&big;".repeat(400); // 24 MB of text: more than MAX_DOCUMENT_BYTES, from a 2 KB use
    for (rule, text) in [
        (
            "one big entity used often",
            format!(r#"<!DOCTYPE svg [<!ENTITY big "{big}">]>{OPEN}<desc>{uses}</desc></svg>"#),
        ),
        (
            "an entity made of entities",
            format!(r#"<!DOCTYPE svg [<!ENTITY a "{big}"><!ENTITY b "&a;&a;&a;&a;">]>{OPEN}<desc>&b;&b;</desc></svg>"#),
        ),
        (
            "an external entity",
            format!(r#"<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/hosts">]>{OPEN}<desc>&x;</desc></svg>"#),
        ),
        (
            "a parameter entity",
            format!(r#"<!DOCTYPE svg [<!ENTITY % p "x">]>{OPEN}</svg>"#),
        ),
    ] {
        let (name, message) =
            parameter_refusal(Drawing::from_svg(&text)).map_err(|error| format!("{rule}: {error}"))?;
        assert_eq!(name, "svg", "{rule}");
        assert!(message.contains("entit"), "{rule}: {message:?}");
    }
    Ok(())
}
