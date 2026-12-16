//! `<text>`: each line of it set in the font the caller gave for its `font-family`, as outlines placed by the element's
//! matrix, so what is imported is shapes like the rest of the file.

use super::{Context, Inherited, inherit, refuse};
use crate::{Drawing, Error, Point, Rect, Shape, Text, Values, text};
use roxmltree::Node;

/// One line to set: where its baseline starts and what it says, with what its element inherits.
struct Line<'a, 'i> {
    from: Node<'a, 'i>,
    at: (f64, f64),
    content: String,
    here: Inherited,
    opacity: f64,
}

/// The shapes of the text element `node` (`here`, `opacity` as its own `inherit` gave them), one for each glyph that has
/// an outline.
///
/// # Errors
/// The text uses what is not read (a list of positions, text that continues a line, `textPath`), or has no font for
/// its `font-family`.
pub(super) fn drawn(
    node: Node<'_, '_>,
    here: &Inherited,
    opacity: f64,
    context: &Context<'_, '_>,
) -> Result<Vec<Drawing>, Error> {
    let mut drawings = Vec::new();
    for line in lines(node, here, opacity, context)? {
        let family = line.here.painting.family.as_deref().ok_or_else(|| {
            refuse(
                line.from,
                "has no font-family: the text needs one to pick the font that sets it",
            )
        })?;
        let font = family
            .split(',')
            .map(|name| name.trim().trim_matches(['"', '\'']))
            .find_map(|name| context.options.fonts.get(name))
            .ok_or_else(|| {
                refuse(
                    line.from,
                    format!(
                        "is set in font-family \"{family}\", and no font is given for it: give one (SvgOptions::font; \
                         from_svg(text, fonts={{\"{}\": font}}) in Python), or convert the text to outlines",
                        family
                            .split(',')
                            .next()
                            .unwrap_or(family)
                            .trim()
                            .trim_matches(['"', '\''])
                    ),
                )
            })?;
        let set = text(
            line.content.as_str(),
            Text::new(font)
                .size(line.here.painting.font_size)
                .align(line.here.painting.anchor)
                .anchor(Point::new(line.at.0, line.at.1)),
        );
        let glyphs = set
            .shapes(&Values::new())
            .map_err(|error| refuse(line.from, error.reason()))?;
        let bounds = glyphs
            .iter()
            .filter_map(|glyph| glyph.path().bounds().ok())
            .reduce(|one, other| {
                let (left, top) = (one.x.min(other.x), one.y.min(other.y));
                let (right, bottom) = (
                    (one.x + one.width).max(other.x + other.width),
                    (one.y + one.height).max(other.y + other.height),
                );
                Rect {
                    x: left,
                    y: top,
                    width: right - left,
                    height: bottom - top,
                }
            });
        for glyph in glyphs {
            let path = glyph
                .path()
                .map_points(|point| Ok(line.here.ctm.apply(point)))
                .map_err(|error| refuse(line.from, error.reason()))?;
            let mut shape = Shape::from_path(context.filled(path, line.from, &line.here)?, 0);
            *shape.attributes_mut() = glyph.attributes().clone();
            if let Some(origin) = glyph.attributes().origin() {
                shape.attributes_mut().origin = Some(line.here.ctm.apply(origin));
            }
            super::name(&mut shape, line.from, &line.here);
            drawings.push(super::painted(
                &Drawing::from(shape),
                line.from,
                &line.here,
                line.opacity,
                bounds,
                context,
            )?);
        }
    }
    Ok(drawings)
}

/// The lines of `node`: its own text at its `x` and `y`, or one for each `tspan` at its own.
fn lines<'a, 'i>(
    node: Node<'a, 'i>,
    here: &Inherited,
    opacity: f64,
    context: &Context<'_, '_>,
) -> Result<Vec<Line<'a, 'i>>, Error> {
    let position = |from: Node<'_, '_>, fallback: Option<(f64, f64)>| -> Result<(f64, f64), Error> {
        for name in ["dx", "dy", "rotate", "textLength"] {
            if from.has_attribute(name) {
                return Err(refuse(
                    from,
                    format!("has {name}: letters moved one by one are not read"),
                ));
            }
        }
        let one = |name: &str| -> Result<Option<f64>, Error> {
            from.attribute(name)
                .map(|value| {
                    value
                        .trim()
                        .trim_end_matches("px")
                        .parse::<f64>()
                        .ok()
                        .filter(|number| number.is_finite())
                        .ok_or_else(|| {
                            refuse(
                                from,
                                format!("has {name}=\"{value}\": it is one number of pixels, not a list"),
                            )
                        })
                })
                .transpose()
        };
        match (one("x")?, one("y")?, fallback) {
            (Some(x), Some(y), _) => Ok((x, y)),
            (None, None, Some(at)) => Ok(at),
            (x, y, None) => Ok((x.unwrap_or(0.0), y.unwrap_or(0.0))),
            _ => Err(refuse(from, "needs both x and y, or neither")),
        }
    };
    let at = position(node, None)?;
    let mut lines = Vec::new();
    let mut own = String::new();
    let tspans = node.children().filter(roxmltree::Node::is_element).count();
    for child in node.children() {
        if let Some(text) = child.text().filter(|_| child.is_text()) {
            own.push_str(text);
        } else if child.is_element() && child.tag_name().name() == "tspan" {
            let (inside, inner_opacity) = inherit(child, here, context)?;
            lines.push(Line {
                from: child,
                at: position(child, (tspans == 1).then_some(at))?,
                content: collapsed(
                    &child
                        .descendants()
                        .filter_map(|d| d.text().filter(|_| d.is_text()))
                        .collect::<String>(),
                ),
                here: inside,
                opacity: inner_opacity * opacity,
            });
        } else if child.is_element() {
            return Err(refuse(child, "is not read: only plain text and <tspan x y> lines are"));
        }
    }
    if !lines.is_empty() && !own.trim().is_empty() {
        return Err(refuse(
            node,
            "mixes text and <tspan>: put each line in its own <tspan x y>, since where a tspan continues needs the text's advance",
        ));
    }
    if lines.is_empty() {
        lines.push(Line {
            from: node,
            at,
            content: collapsed(&own),
            here: here.clone(),
            opacity,
        });
    }
    lines.retain(|line| !line.content.is_empty());
    Ok(lines)
}

/// `text` with each run of white space one space and none at either end, as SVG reads text by default.
fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
