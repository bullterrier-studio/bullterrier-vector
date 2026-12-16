//! The `<style>` sheets of a document: rules of one simple selector (`.class`, `#id`, an element name or `*`), the
//! kind Illustrator writes (`.st0{fill:#69B53F;}`). Anything else is refused, never skipped.

use roxmltree::Node;

/// What a selector matches.
enum Selector {
    Any,
    Element(String),
    Class(String),
    Id(String),
}

impl Selector {
    /// Its weight: an id beats a class beats an element.
    fn specificity(&self) -> u8 {
        match self {
            Self::Any => 0,
            Self::Element(_) => 1,
            Self::Class(_) => 2,
            Self::Id(_) => 3,
        }
    }

    fn matches(&self, node: Node<'_, '_>) -> bool {
        match self {
            Self::Any => true,
            Self::Element(name) => node.tag_name().name() == name,
            Self::Class(name) => node
                .attribute("class")
                .is_some_and(|classes| classes.split_whitespace().any(|class| class == name)),
            Self::Id(name) => node.attribute("id") == Some(name.as_str()),
        }
    }
}

/// One selector with its declarations.
struct Rule {
    selector: Selector,
    declarations: Vec<(String, String)>,
}

/// The rules of every `<style>` of a document, in the order written.
#[derive(Default)]
pub(super) struct Sheet {
    rules: Vec<Rule>,
}

impl Sheet {
    /// The sheet of the `<style>` elements of `root`'s document.
    ///
    /// # Errors
    /// A `<style>` of a type other than `text/css`, a rule with a selector that is not one simple selector, or an
    /// at-rule, as a phrase to follow `<style>`.
    pub(super) fn read(root: Node<'_, '_>) -> Result<Self, String> {
        let mut sheet = Self::default();
        for style in root
            .descendants()
            .filter(|node| node.is_element() && node.tag_name().name() == "style")
        {
            if let Some(kind) = style
                .attribute("type")
                .filter(|kind| !kind.is_empty() && *kind != "text/css")
            {
                return Err(format!("has type=\"{kind}\": only text/css is read"));
            }
            let css: String = style.children().filter_map(|child| child.text()).collect();
            sheet.add(&css)?;
        }
        Ok(sheet)
    }

    fn add(&mut self, css: &str) -> Result<(), String> {
        let mut rest = without_comments(css);
        while let Some(open) = rest.find('{') {
            let prelude = rest[..open].trim().to_owned();
            if prelude.starts_with('@') {
                return Err(format!("has {prelude}: at-rules are not read"));
            }
            let close = rest[open..]
                .find('}')
                .ok_or_else(|| format!("has a rule for {prelude} that is never closed"))?
                + open;
            let declarations = rest[open + 1..close]
                .split(';')
                .map(str::trim)
                .filter(|declaration| !declaration.is_empty())
                .map(|declaration| {
                    let (name, value) = declaration
                        .split_once(':')
                        .ok_or_else(|| format!("has a declaration without a colon: {declaration:?}"))?;
                    Ok((
                        name.trim().to_owned(),
                        value.trim().trim_end_matches("!important").trim().to_owned(),
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            for selector in prelude.split(',').map(str::trim) {
                self.rules.push(Rule {
                    selector: selector_of(selector)?,
                    declarations: declarations.clone(),
                });
            }
            rest = rest[close + 1..].to_owned();
        }
        if rest.trim().is_empty() {
            Ok(())
        } else {
            Err(format!("has text that is not a rule: {:?}", rest.trim()))
        }
    }

    /// The declarations that apply to `node`, the ones that win last: a heavier selector after a lighter, a later rule
    /// after an earlier of the same weight.
    pub(super) fn declarations(&self, node: Node<'_, '_>) -> Vec<(&str, &str)> {
        let mut found: Vec<(u8, usize, &Rule)> = self
            .rules
            .iter()
            .enumerate()
            .filter(|(_, rule)| rule.selector.matches(node))
            .map(|(order, rule)| (rule.selector.specificity(), order, rule))
            .collect();
        found.sort_by_key(|(weight, order, _)| (*weight, *order));
        found
            .into_iter()
            .flat_map(|(_, _, rule)| {
                rule.declarations
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str()))
            })
            .collect()
    }
}

fn selector_of(text: &str) -> Result<Selector, String> {
    let name = |word: &str| {
        let word_ok = !word.is_empty()
            && !word.starts_with(|c: char| c.is_ascii_digit() || c == '-')
            && word.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
        word_ok.then(|| word.to_owned())
    };
    let parsed = match text {
        "*" => Some(Selector::Any),
        _ if text.starts_with('.') => name(&text[1..]).map(Selector::Class),
        _ if text.starts_with('#') => name(&text[1..]).map(Selector::Id),
        _ => name(text).map(Selector::Element),
    };
    parsed.ok_or_else(|| format!("has the selector {text:?}: only .class, #id, element and * selectors are read"))
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start..].find("*/").map_or("", |end| &rest[start + end + 2..]);
    }
    out.push_str(rest);
    out
}
