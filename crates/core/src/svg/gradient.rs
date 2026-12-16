//! `fill="url(#id)"` read from the `linearGradient` or `radialGradient` the id names, as the gradient paint of a shape:
//! its coordinates worked through the units, `gradientTransform` and the transform of the element, so that they are
//! design pixels as `Gradient` asks.

use super::affine::Affine;
use super::style;
use super::{Context, Inherited, refuse};
use crate::{Color, Error, Gradient, Paint, Point, Rect};
use roxmltree::Node;

/// How long a chain of `href`s from one gradient to the next may run: far more than an editor writes.
const MAX_CHAIN: usize = 16;

/// The paint `id` names for the element `node`, whose outline has `bounds` (before its transform), at `opacity`.
///
/// # Errors
/// `id` is not a gradient of this file, or the gradient is not read as drawn: a `spreadMethod` other than `pad`, a
/// focal point, a radial gradient that the matrix makes an ellipse, a percentage in user space, a box with no size
/// where the gradient is on the box, or an `href` chain that goes round.
pub(super) fn paint(
    id: &str,
    node: Node<'_, '_>,
    here: &Inherited,
    bounds: Option<Rect>,
    opacity: f64,
    context: &Context<'_, '_>,
) -> Result<Paint, Error> {
    let first = *context.ids.get(id).ok_or_else(|| {
        refuse(
            node,
            format!("is painted with url(#{id}), which is not an element of this file"),
        )
    })?;
    let kind = first.tag_name().name();
    if kind != "linearGradient" && kind != "radialGradient" {
        return Err(refuse(
            node,
            format!("is painted with url(#{id}), a <{kind}>: only linear and radial gradients are read"),
        ));
    }
    let chain = chain(first, node)?;
    // what only a gradient of the same kind passes on
    let geometry = |name: &str| {
        chain
            .iter()
            .filter(|link| link.tag_name().name() == kind)
            .find_map(|link| link.attribute(name))
    };
    let on_box = on_box(id, node, &chain)?;
    let number = |name: &str, default: &str| -> Result<f64, Error> {
        let text = geometry(name).unwrap_or(default).trim();
        let (digits, percent) = text.strip_suffix('%').map_or((text, false), |digits| (digits, true));
        if percent && !on_box {
            return Err(refuse(
                node,
                format!(
                    "is painted with url(#{id}) whose {name}=\"{text}\" is a % of the viewport, which is not read in user space"
                ),
            ));
        }
        let value = digits
            .trim_end_matches("px")
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| {
                refuse(
                    node,
                    format!("is painted with url(#{id}) whose {name}=\"{text}\" is not a number"),
                )
            })?;
        Ok(if percent { value / 100.0 } else { value })
    };
    let matrix = placement(id, node, here, bounds, on_box, &chain)?;
    let stops = stops(&chain, here, opacity, context)?;
    match stops.as_slice() {
        [] => return Ok(Paint::Color(Color::NONE)),
        &[(_, only)] => return Ok(Paint::Color(only)),
        _ => {}
    }
    let last = stops.last().map_or(Color::NONE, |&(_, color)| color);
    let gradient = if kind == "linearGradient" {
        let (from, to) = (
            Point::new(number("x1", "0")?, number("y1", "0")?),
            Point::new(number("x2", "1")?, number("y2", "0")?),
        );
        if from == to {
            // SVG: a gradient of no length is its last stop's colour
            return Ok(Paint::Color(last));
        }
        // t is a linear function of the point however the matrix stretches it: its direction and rate give a line
        let (start, end) = matrix.gradient_line(from, to).ok_or_else(|| {
            refuse(
                node,
                format!("is painted with url(#{id}), a gradient with no direction (its two points are one, or its matrix flattens)"),
            )
        })?;
        Gradient::linear(start, end, stops)
    } else {
        let (cx, cy) = (number("cx", "0.5")?, number("cy", "0.5")?);
        for (name, centre) in [("fx", cx), ("fy", cy)] {
            if geometry(name).is_some() && number(name, "0")?.total_cmp(&centre).is_ne() {
                return Err(refuse(
                    node,
                    format!(
                        "is painted with url(#{id}) whose {name} is a focal point away from the centre, which is not read"
                    ),
                ));
            }
        }
        let radius = number("r", "0.5")?;
        if radius == 0.0 {
            // SVG: a gradient of no radius is its last stop's colour
            return Ok(Paint::Color(last));
        }
        let scale = matrix.even_scale().ok_or_else(|| {
            refuse(
                node,
                format!("is painted with url(#{id}), a radial gradient that its box or transform stretches into an ellipse, which is not read: use a square box, or user space under an even scale"),
            )
        })?;
        Gradient::radial(matrix.apply(Point::new(cx, cy)), radius * scale, stops)
    };
    gradient
        .map(Paint::Gradient)
        .map_err(|error| refuse(node, format!("is painted with url(#{id}), which {}", error.reason())))
}

/// `first` and the gradients its `href`s name in turn.
fn chain<'a, 'i>(first: Node<'a, 'i>, node: Node<'_, '_>) -> Result<Vec<Node<'a, 'i>>, Error> {
    let mut links = vec![first];
    while let Some(link) = links.last().and_then(|last| {
        last.attribute("href")
            .or_else(|| last.attribute(("http://www.w3.org/1999/xlink", "href")))
    }) {
        let next = link
            .strip_prefix('#')
            .and_then(|id| first.document().descendants().find(|n| n.attribute("id") == Some(id)))
            .filter(|next| matches!(next.tag_name().name(), "linearGradient" | "radialGradient"))
            .ok_or_else(|| {
                refuse(
                    node,
                    format!("is painted with a gradient whose href=\"{link}\" is not a gradient of this file"),
                )
            })?;
        if links.contains(&next) || links.len() >= MAX_CHAIN {
            return Err(refuse(
                node,
                "is painted with a gradient whose href chain goes back to itself",
            ));
        }
        links.push(next);
    }
    Ok(links)
}

/// The stops of the first gradient of `chain` that has any: offsets made to rise from 0 to 1, colours faded by `opacity`.
fn stops(
    chain: &[Node<'_, '_>],
    here: &Inherited,
    opacity: f64,
    context: &Context<'_, '_>,
) -> Result<Vec<(f64, Color)>, Error> {
    let Some(holder) = chain.iter().find(|link| {
        link.children()
            .any(|child| child.is_element() && child.tag_name().name() == "stop")
    }) else {
        return Ok(Vec::new());
    };
    let mut stops: Vec<(f64, Color)> = Vec::new();
    for stop in holder
        .children()
        .filter(|child| child.is_element() && child.tag_name().name() == "stop")
    {
        let declared = style::declared(
            stop.attributes()
                .filter(|attribute| attribute.namespace().is_none())
                .map(|attribute| (attribute.name(), attribute.value())),
            &context.sheet.declarations(stop),
            stop.attribute("style"),
        )
        .map_err(|why| refuse(stop, why))?;
        let offset = stop.attribute("offset").unwrap_or("0").trim();
        let fraction = offset
            .strip_suffix('%')
            .map_or_else(
                || offset.parse::<f64>(),
                |percent| percent.parse::<f64>().map(|value| value / 100.0),
            )
            .ok()
            .filter(|value| value.is_finite())
            .ok_or_else(|| refuse(stop, format!("has offset=\"{offset}\": it is a number or a percentage")))?;
        let before = stops.last().map_or(0.0, |&(before, _)| before);
        let colour = style::stop(&declared, here.painting.color).map_err(|why| refuse(stop, why))?;
        stops.push((
            fraction.clamp(0.0, 1.0).max(before),
            style::faded(colour.0, colour.1 * opacity),
        ));
    }
    Ok(stops)
}

/// Whether the gradient is on the bounding box of what it paints (the default) and not in user space.
fn on_box(id: &str, node: Node<'_, '_>, chain: &[Node<'_, '_>]) -> Result<bool, Error> {
    let own = |name: &str| chain.iter().find_map(|link| link.attribute(name));
    if let Some(spread) = own("spreadMethod").filter(|spread| *spread != "pad") {
        return Err(refuse(
            node,
            format!("is painted with url(#{id}), whose spreadMethod=\"{spread}\" is not read: only pad is"),
        ));
    }
    Ok(match own("gradientUnits") {
        None | Some("objectBoundingBox") => true,
        Some("userSpaceOnUse") => false,
        Some(other) => {
            return Err(refuse(
                node,
                format!("is painted with url(#{id}) with gradientUnits=\"{other}\""),
            ));
        }
    })
}

/// The matrix from the gradient's own coordinates to the design frame: the box (if any) and `gradientTransform`
/// inside the transform of the element painted.
fn placement(
    id: &str,
    node: Node<'_, '_>,
    here: &Inherited,
    bounds: Option<Rect>,
    on_box: bool,
    chain: &[Node<'_, '_>],
) -> Result<Affine, Error> {
    let own = |name: &str| chain.iter().find_map(|link| link.attribute(name));
    // the gradient's own transform acts inside its coordinate system, which the box (if any) then places
    let mut matrix = here.ctm;
    if on_box {
        let bounds = bounds
            .filter(|rect| rect.width > 0.0 && rect.height > 0.0)
            .ok_or_else(|| {
                refuse(
                    node,
                    format!("is painted with url(#{id}) on its box, and its box has no width or no height"),
                )
            })?;
        matrix = matrix.after(Affine::box_of(bounds.x, bounds.y, bounds.width, bounds.height));
    }
    if let Some(text) = own("gradientTransform") {
        matrix = matrix.after(Affine::parse(text).map_err(|why| {
            refuse(
                node,
                format!("is painted with url(#{id}) whose gradientTransform=\"{text}\" {why}"),
            )
        })?);
    }
    Ok(matrix)
}
