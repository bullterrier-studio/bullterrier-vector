//! The entities of a `<!DOCTYPE>`, checked before the parser expands them: `roxmltree` stops billion laughs and loops
//! but not a quadratic blow-up (one big entity used in a second, the second used often), and caps nothing by size. So
//! only entities that hold plain text are read, and what the uses of them would add to the document is counted first.

use crate::Error;
use crate::limits::MAX_DOCUMENT_BYTES;
use std::collections::BTreeMap;

/// `Ok` when every `<!ENTITY>` of `text` is a name and a quoted value with no reference in it, and the text with its
/// entities expanded stays within `MAX_DOCUMENT_BYTES`.
///
/// An entity of plain text expands to exactly its length at each use, so the size is the sum over the uses: nothing
/// is allocated for it here, and nothing is expanded by the parser until it is known to fit.
///
/// # Errors
/// [`Error::Parameter`] naming `svg`: an entity that is a parameter entity (`%`), an external one (`SYSTEM`,
/// `PUBLIC`), one with a `&` reference inside its value, or too much expansion.
pub(super) fn check_entities(text: &str) -> Result<(), Error> {
    let refuse = |message: String| Error::parameter("svg", message);
    let mut declared: BTreeMap<&str, usize> = BTreeMap::new();
    for (at, _) in text.match_indices("<!ENTITY") {
        let mut rest = text[at + "<!ENTITY".len()..].trim_start();
        if rest.starts_with('%') {
            return Err(refuse(
                "declares a parameter entity (<!ENTITY %), which is not read".to_owned(),
            ));
        }
        let name_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let name = &rest[..name_end];
        rest = rest[name_end..].trim_start();
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
            return Err(refuse(format!(
                "declares the entity {name} as an external one (SYSTEM or PUBLIC): entities are read only as quoted text"
            )));
        };
        let value = &rest[1..];
        let Some(value_end) = value.find(quote) else {
            return Err(refuse(format!(
                "declares the entity {name} with a value that is never closed"
            )));
        };
        let value = &value[..value_end];
        if value.contains('&') {
            return Err(refuse(format!(
                "declares the entity {name} with a reference inside its value: entities made of entities can expand \
                 without bound, so only plain text is read"
            )));
        }
        declared.insert(name, value.len());
    }
    if declared.is_empty() {
        return Ok(());
    }
    let mut expanded = text.len();
    for (at, _) in text.match_indices('&') {
        let Some(end) = text[at..].find(';') else { continue };
        if let Some(size) = declared.get(&text[at + 1..at + end]) {
            expanded = expanded.saturating_add(*size);
        }
    }
    if expanded > MAX_DOCUMENT_BYTES {
        return Err(refuse(format!(
            "expands its entities to {expanded} bytes, past MAX_DOCUMENT_BYTES {MAX_DOCUMENT_BYTES}"
        )));
    }
    Ok(())
}
