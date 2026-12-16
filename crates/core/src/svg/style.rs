//! The presentation properties an element carries (attributes and the inline `style`) and what a group hands down.

use crate::{Align, Cap, Color, Join};
use std::collections::BTreeMap;

/// The properties that are read.
const READ: [&str; 18] = [
    "clip-path",
    "clip-rule",
    "fill-rule",
    "stop-color",
    "stop-opacity",
    "color",
    "font-family",
    "font-size",
    "text-anchor",
    "fill",
    "fill-opacity",
    "stroke",
    "stroke-opacity",
    "stroke-width",
    "stroke-linejoin",
    "stroke-linecap",
    "stroke-miterlimit",
    "opacity",
];

/// The properties that change what is drawn and are not read: each with the values that change nothing, and what to
/// do instead. Any other value raises.
const REFUSED: [(&str, &[&str], &str); 19] = [
    ("mask", &["none"], "masks are not read"),
    ("filter", &["none"], "filters are not read"),
    ("marker", &["none"], "markers are not read"),
    ("marker-start", &["none"], "markers are not read"),
    ("marker-mid", &["none"], "markers are not read"),
    ("marker-end", &["none"], "markers are not read"),
    ("stroke-dasharray", &["none"], "dashes are not read"),
    ("mix-blend-mode", &["normal"], "blend modes are not read"),
    (
        "paint-order",
        &["normal"],
        "a stroke under the fill is not read: draw the stroke as its own shape",
    ),
    ("vector-effect", &["none"], "non-scaling strokes are not read"),
    (
        "transform-origin",
        &[],
        "a transform about another point is not read: write it in the transform attribute, where rotate(angle x y) turns about a point",
    ),
    (
        "display",
        &["inline", "block"],
        "hidden elements are not read: delete them",
    ),
    ("visibility", &["visible"], "hidden elements are not read: delete them"),
    (
        "letter-spacing",
        &["normal", "0"],
        "spaced letters are not read: set the text without spacing",
    ),
    (
        "word-spacing",
        &["normal", "0"],
        "spaced words are not read: set the text without spacing",
    ),
    (
        "text-decoration",
        &["none"],
        "underlines and strikes are not read: draw them as shapes",
    ),
    (
        "dominant-baseline",
        &["auto", "alphabetic"],
        "only the alphabetic baseline is read",
    ),
    (
        "alignment-baseline",
        &["auto", "baseline", "alphabetic"],
        "only the alphabetic baseline is read",
    ),
    ("baseline-shift", &["baseline", "0"], "a shifted baseline is not read"),
];

/// The first refusal among `declared`, as `name="value": why`.
pub(super) fn refusal(declared: &BTreeMap<String, String>) -> Option<String> {
    REFUSED.iter().find_map(|(name, neutral, advice)| {
        let value = declared.get(*name)?;
        (!neutral.contains(&value.as_str())).then(|| format!("has {name}=\"{value}\": {advice}"))
    })
}

/// The properties named in `attributes`, in the rules of the `sheet` that apply and in the declarations of `style`, each
/// winning over the one before, among those
/// that are read or refused. Others (`data-*`, `isolation`, `shape-rendering`, an editor's own) do not change what is
/// drawn here and are left out.
///
/// # Errors
/// A declaration of `style` that has no colon, or that sets `transform`.
pub(super) fn declared<'a>(
    attributes: impl Iterator<Item = (&'a str, &'a str)>,
    sheet: &[(&str, &str)],
    style: Option<&str>,
) -> Result<BTreeMap<String, String>, String> {
    let known = |name: &str| READ.contains(&name) || REFUSED.iter().any(|(refused, _, _)| *refused == name);
    let mut found: BTreeMap<String, String> = attributes
        .filter(|(name, _)| known(name))
        .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
        .collect();
    for (name, value) in sheet {
        if known(name) {
            found.insert((*name).to_owned(), (*value).to_owned());
        }
    }
    for declaration in style
        .unwrap_or_default()
        .split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        let (name, value) = declaration
            .split_once(':')
            .ok_or_else(|| format!("has a style declaration without a colon: {declaration:?}"))?;
        if name.trim() == "transform" {
            return Err(format!(
                "has transform in style: write it as the transform attribute, got {declaration:?}"
            ));
        }
        if known(name.trim()) {
            found.insert(name.trim().to_owned(), value.trim().to_owned());
        }
    }
    Ok(found)
}

/// What a fill or stroke is painted with: a colour, or the gradient an id names.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Ink {
    Color(Color),
    Gradient(String),
}

/// What is painted and how, as a group hands it down to what it holds.
#[derive(Debug, Clone)]
pub(super) struct Painting {
    pub(super) fill: Ink,
    pub(super) fill_opacity: f64,
    pub(super) stroke: Ink,
    pub(super) stroke_opacity: f64,
    pub(super) stroke_width: f64,
    pub(super) join: Join,
    pub(super) cap: Cap,
    pub(super) miter_limit: f64,
    /// Whether the even-odd rule fills (else the nonzero rule), and the same for the shapes of a `clipPath`.
    pub(super) even_odd: bool,
    pub(super) clip_even_odd: bool,
    /// What `currentColor` is: the `color` of the nearest element that sets one, else the caller's.
    pub(super) color: Option<Color>,
    /// The `font-family` list as written.
    pub(super) family: Option<String>,
    pub(super) font_size: f64,
    pub(super) anchor: Align,
}

impl Default for Painting {
    /// SVG's own defaults: filled black, not stroked, a stroke 1 wide with mitered joins and butt caps.
    fn default() -> Self {
        Self {
            fill: Ink::Color(Color::hex(0)),
            fill_opacity: 1.0,
            stroke: Ink::Color(Color::NONE),
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            join: Join::Miter,
            cap: Cap::Butt,
            miter_limit: 4.0,
            even_odd: false,
            clip_even_odd: false,
            color: None,
            family: None,
            font_size: 16.0,
            anchor: Align::Left,
        }
    }
}

impl Painting {
    /// This painting with the properties `declared` set over it.
    ///
    /// # Errors
    /// The property that cannot be read, as a phrase to follow the element.
    pub(super) fn with(mut self, declared: &BTreeMap<String, String>) -> Result<Self, String> {
        for (name, value) in declared {
            let value = value.as_str();
            match name.as_str() {
                "color" => self.color = Some(colour(name, value, self.color)?),
                "fill" => self.fill = ink(name, value, self.color)?,
                "stroke" => self.stroke = ink(name, value, self.color)?,
                "fill-rule" => {
                    self.even_odd = match value {
                        "nonzero" => false,
                        "evenodd" => true,
                        _ => return Err(format!("has {name}=\"{value}\": it is nonzero or evenodd")),
                    };
                }
                "clip-rule" => {
                    self.clip_even_odd = match value {
                        "nonzero" => false,
                        "evenodd" => true,
                        _ => return Err(format!("has {name}=\"{value}\": it is nonzero or evenodd")),
                    };
                }
                "font-family" => self.family = Some(value.to_owned()),
                "font-size" => {
                    self.font_size = length(name, value)?;
                    if self.font_size <= 0.0 {
                        return Err(format!("has {name}=\"{value}\": it is above 0"));
                    }
                }
                "text-anchor" => {
                    self.anchor = match value {
                        "start" => Align::Left,
                        "middle" => Align::Center,
                        "end" => Align::Right,
                        _ => return Err(format!("has {name}=\"{value}\": it is start, middle or end")),
                    };
                }
                "fill-opacity" => self.fill_opacity = fraction(name, value)?,
                "stroke-opacity" => self.stroke_opacity = fraction(name, value)?,
                "stroke-width" => self.stroke_width = length(name, value)?,
                "stroke-miterlimit" => self.miter_limit = number(name, value)?,
                "stroke-linejoin" => {
                    self.join = match value {
                        "miter" => Join::Miter,
                        "round" => Join::Round,
                        "bevel" => Join::Bevel,
                        _ => return Err(format!("has {name}=\"{value}\": it is miter, round or bevel")),
                    };
                }
                "stroke-linecap" => {
                    self.cap = match value {
                        "butt" => Cap::Butt,
                        "round" => Cap::Round,
                        "square" => Cap::Square,
                        _ => return Err(format!("has {name}=\"{value}\": it is butt, round or square")),
                    };
                }
                _ => {}
            }
        }
        Ok(self)
    }
}

/// The element's own `opacity`, which is not handed down.
///
/// # Errors
/// A value that is not a number from 0 to 1.
pub(super) fn opacity(declared: &BTreeMap<String, String>) -> Result<f64, String> {
    declared
        .get("opacity")
        .map_or(Ok(1.0), |value| fraction("opacity", value))
}

/// `color` with its alpha multiplied by `opacity`.
pub(super) fn faded(color: Color, opacity: f64) -> Color {
    color.rgba().map_or(color, |[red, green, blue, alpha]| {
        Color::from_bytes([red, green, blue, scaled(f64::from(alpha) * opacity)])
    })
}

/// A byte from `value`, which is from 0 to 255.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "an alpha times an opacity from 0 to 1 is rounded and within 0 to 255"
)]
fn scaled(value: f64) -> u8 {
    value.round() as u8
}

fn number(name: &str, value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("has {name}=\"{value}\": it is not a number"))
}

fn fraction(name: &str, value: &str) -> Result<f64, String> {
    let number = number(name, value)?;
    if (0.0..=1.0).contains(&number) {
        Ok(number)
    } else {
        Err(format!("has {name}=\"{value}\": it is from 0 to 1"))
    }
}

fn length(name: &str, value: &str) -> Result<f64, String> {
    let number = number(name, value.strip_suffix("px").unwrap_or(value))?;
    if number >= 0.0 {
        Ok(number)
    } else {
        Err(format!("has {name}=\"{value}\": it is not negative"))
    }
}

/// What a stop paints: its `stop-color` (black unless set) and its `stop-opacity`, `current` standing for `currentColor`.
///
/// # Errors
/// A colour or opacity that cannot be read.
pub(super) fn stop(declared: &BTreeMap<String, String>, current: Option<Color>) -> Result<(Color, f64), String> {
    let color = declared
        .get("stop-color")
        .map_or(Ok(Color::hex(0)), |value| colour("stop-color", value, current))?;
    let opacity = declared
        .get("stop-opacity")
        .map_or(Ok(1.0), |value| fraction("stop-opacity", value))?;
    Ok((color, opacity))
}

/// The id of a reference `url(#id)`, as the first thing in `value` (a fallback after it is not read).
pub(super) fn reference(value: &str) -> Option<&str> {
    value
        .strip_prefix("url(")?
        .split(')')
        .next()
        .map(|inside| inside.trim().trim_matches(['"', '\'']))
        .and_then(|inside| inside.strip_prefix('#'))
        .filter(|id| !id.is_empty())
}

/// A paint: a colour, or `url(#id)`, the gradient with that id.
fn ink(name: &str, value: &str, current: Option<Color>) -> Result<Ink, String> {
    if !value.starts_with("url(") {
        return colour(name, value, current).map(Ink::Color);
    }
    reference(value)
        .map(|id| Ink::Gradient(id.to_owned()))
        .ok_or_else(|| format!("has {name}=\"{value}\": a reference is url(#id) to an element of this file"))
}

/// A colour as `#rgb`, `#rrggbb`, `#rrggbbaa`, `none` or `currentColor`, which is `current`.
fn colour(name: &str, value: &str, current: Option<Color>) -> Result<Color, String> {
    if value == "currentColor" {
        return current.ok_or_else(|| {
            format!(
                "has {name}=\"currentColor\", a colour the file does not set: give one (SvgOptions::color; from_svg(text, color=..) in Python) or set color on an element"
            )
        });
    }
    if value.starts_with("url(") {
        return Err(format!(
            "has {name}=\"{value}\": only fill and stroke are painted with a gradient"
        ));
    }
    if let Some(color) = named(value) {
        return Ok(color);
    }
    Color::parse(value).map_err(|_| unreadable(name, value))
}

/// The colour a basic colour name stands for (the 16 of CSS 2, `grey` and `transparent`): what a design tool writes
/// (`white` for the fill of a clip), not the whole list of the standard.
fn named(value: &str) -> Option<Color> {
    let hex = match value {
        "black" => 0x00_00_00,
        "silver" => 0xc0_c0_c0,
        "gray" | "grey" => 0x80_80_80,
        "white" => 0xff_ff_ff,
        "maroon" => 0x80_00_00,
        "red" => 0xff_00_00,
        "purple" => 0x80_00_80,
        "fuchsia" => 0xff_00_ff,
        "green" => 0x00_80_00,
        "lime" => 0x00_ff_00,
        "olive" => 0x80_80_00,
        "yellow" => 0xff_ff_00,
        "navy" => 0x00_00_80,
        "blue" => 0x00_00_ff,
        "teal" => 0x00_80_80,
        "aqua" => 0x00_ff_ff,
        "transparent" => return Some(Color::NONE),
        _ => return None,
    };
    Some(Color::hex(hex))
}

fn unreadable(name: &str, value: &str) -> String {
    format!(
        "has {name}=\"{value}\": a colour is read as #rgb, #rrggbb, #rrggbbaa or none (the 17 basic names are read; no rgb())"
    )
}
