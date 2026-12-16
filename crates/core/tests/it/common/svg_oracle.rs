//! A second renderer for the SVG a drawing writes: `resvg` draws it, and the picture is compared with `to_rgba`. It
//! says whether the SVG shows what the pixels show, which the XML alone cannot (a blur is a filter, not a number).
//! Anti-aliased edges are not compared closely: the two renderers cover a curved edge differently by up to a quarter
//! of the range (measured), where inside a smooth area they agree to a few levels.

use super::{Ring, rings};
use bullterrier_vector::{Drawing, Path, Size, SvgOptions, Values};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg;
use std::collections::BTreeMap;

pub(crate) type Attributes = BTreeMap<String, String>;

fn expected(pairs: &[(&str, &str)]) -> Attributes {
    pairs
        .iter()
        .map(|&(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// One element of the SVG: its name, its attributes, and its children.
#[derive(Debug, PartialEq)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) attributes: Attributes,
    pub(crate) children: Vec<Element>,
}

fn read(node: roxmltree::Node<'_, '_>) -> Element {
    Element {
        name: node.tag_name().name().to_owned(),
        attributes: node
            .attributes()
            .map(|attribute| (attribute.name().to_owned(), attribute.value().to_owned()))
            .collect(),
        children: node.children().filter(roxmltree::Node::is_element).map(read).collect(),
    }
}

/// The elements under the root of the SVG of `drawing` at `side` by `side`.
pub(crate) fn body(drawing: &Drawing, side: f64) -> Result<Vec<Element>, Box<dyn std::error::Error>> {
    let text = drawing.to_svg(Size::px(side, side), &Values::new())?;
    let document = roxmltree::Document::parse(&text)?;
    Ok(read(document.root_element()).children)
}

pub(crate) fn element(name: &str, attributes: &[(&str, &str)], children: Vec<Element>) -> Element {
    Element {
        name: name.to_owned(),
        attributes: expected(attributes),
        children,
    }
}

/// The numbers of an element tree, in order: each attribute value that is one.
pub(crate) fn numbers(elements: &[Element]) -> Vec<f64> {
    let mut found = Vec::new();
    for element in elements {
        for (name, value) in &element.attributes {
            // the opacity of a colour is a share, not a length
            if name.ends_with("opacity") {
                continue;
            }
            if let Ok(number) = value.parse() {
                found.push(number);
            }
        }
        found.extend(numbers(&element.children));
    }
    found
}

/// How far the SVG of a drawing is from its pixels.
#[derive(Debug)]
pub(crate) struct Agreement {
    /// The largest difference of a channel (alpha, or a colour times its alpha) in a pixel that is not on an edge.
    pub(crate) interior: u8,
    /// How many pixels on an edge differ by more than 40 levels in some channel.
    pub(crate) edge_over_40: usize,
    /// How many pixels are on an edge.
    pub(crate) edge_pixels: usize,
}

impl Agreement {
    /// Whether the two renderers show the same picture: inside the shapes within 4 levels, and on at most one edge
    /// pixel in a hundred more than 40 levels apart.
    pub(crate) fn is_close(&self) -> bool {
        self.interior <= 4 && self.edge_over_40 * 100 <= self.edge_pixels
    }
}

/// The channels of a pixel as `[alpha, red * alpha, green * alpha, blue * alpha]`, each 0 to 255.
fn premultiplied([red, green, blue, alpha]: [u8; 4]) -> [i32; 4] {
    let times = |channel: u8| (i32::from(channel) * i32::from(alpha) + 127) / 255;
    [i32::from(alpha), times(red), times(green), times(blue)]
}

/// The pixels of `drawing` as `to_rgba` draws them and as `resvg` draws its SVG, compared.
pub(crate) fn svg_agrees(
    drawing: &Drawing,
    width: usize,
    height: usize,
) -> Result<Agreement, Box<dyn std::error::Error>> {
    #[expect(clippy::cast_precision_loss, reason = "test sizes are small")]
    let size = Size::px(width as f64, height as f64);
    let ours = drawing.to_rgba(size, &Values::new())?;
    let svg = drawing.to_svg(size, &Values::new())?;
    compare(&ours, &svg, &usvg::Options::default(), width, height)
}

/// The pixels of `Drawing::from_svg(source)` as `to_rgba` draws them and the pixels `resvg` draws from `source` itself,
/// compared: whether the import shows what the file shows. `source` is scaled to fill the `width` by `height` frame.
pub(crate) fn import_agrees(
    source: &str,
    width: usize,
    height: usize,
) -> Result<Agreement, Box<dyn std::error::Error>> {
    import_agrees_with(
        source,
        source,
        &SvgOptions::new(),
        &usvg::Options::default(),
        width,
        height,
    )
}

/// [`import_agrees`] for an import of `source` given `options`, where `resvg` draws `file` (the same picture, with what
/// the options give written into it) with `render` (its fonts, for one).
pub(crate) fn import_agrees_with(
    source: &str,
    file: &str,
    options: &SvgOptions,
    render: &usvg::Options<'_>,
    width: usize,
    height: usize,
) -> Result<Agreement, Box<dyn std::error::Error>> {
    #[expect(clippy::cast_precision_loss, reason = "test sizes are small")]
    let size = Size::px(width as f64, height as f64);
    let ours = Drawing::from_svg_with(source, options)?.to_rgba(size, &Values::new())?;
    if ours.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
        return Err("the import paints nothing".into());
    }
    compare(&ours, file, render, width, height)
}

/// `ours` (straight RGBA) against what `resvg` draws from `svg` at `width` by `height`.
fn compare(
    ours: &[u8],
    svg: &str,
    render: &usvg::Options<'_>,
    width: usize,
    height: usize,
) -> Result<Agreement, Box<dyn std::error::Error>> {
    let tree = usvg::Tree::from_str(svg, render)?;
    let mut pixmap = Pixmap::new(u32::try_from(width)?, u32::try_from(height)?).ok_or("no pixmap")?;
    // the source's own size is the frame: scale it to the pixmap as `to_rgba` scales the design frame
    let scale = Transform::from_scale(
        f32::from(u16::try_from(width)?) / tree.size().width(),
        f32::from(u16::try_from(height)?) / tree.size().height(),
    );
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    // the pixmap is premultiplied, `to_rgba` straight
    let theirs: Vec<[i32; 4]> = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[red, green, blue, alpha]| [i32::from(alpha), i32::from(red), i32::from(green), i32::from(blue)])
        .collect();
    let ours: Vec<[i32; 4]> = ours
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&pixel| premultiplied(pixel))
        .collect();
    let (mut interior, mut edge_over_40, mut edge_pixels) = (0, 0, 0);
    for y in 0..height {
        for x in 0..width {
            let differs = (0..4)
                .map(|channel| (ours[y * width + x][channel] - theirs[y * width + x][channel]).abs())
                .max()
                .unwrap_or(0);
            // an edge: the picture changes by 24 levels or more somewhere in the 3 by 3 pixels around it
            let nearby = |channel: usize| {
                let values = (y.saturating_sub(1)..=(y + 1).min(height - 1))
                    .flat_map(|row| (x.saturating_sub(1)..=(x + 1).min(width - 1)).map(move |column| (row, column)))
                    .map(|(row, column)| ours[row * width + column][channel]);
                (values.clone().max().unwrap_or(0), values.min().unwrap_or(0))
            };
            let on_edge = (0..4).any(|channel| {
                let (most, least) = nearby(channel);
                most - least >= 24
            });
            if on_edge {
                edge_pixels += 1;
                edge_over_40 += usize::from(differs > 40);
            } else {
                interior = interior.max(differs);
            }
        }
    }
    Ok(Agreement {
        interior: u8::try_from(interior)?,
        edge_over_40,
        edge_pixels,
    })
}

/// The dots of the SVG: the polygons of the `<path>` that the `<g clip-path>` holds.
pub(crate) fn dots_of(svg: &str) -> Result<Vec<Ring>, Box<dyn std::error::Error>> {
    let document = roxmltree::Document::parse(svg)?;
    let mut found = Vec::new();
    for group in document.descendants().filter(|node| {
        node.attribute("clip-path")
            .is_some_and(|clip| clip.starts_with("url(#halftone-"))
    }) {
        for path in group.children().filter(roxmltree::Node::is_element) {
            found.extend(rings(&Path::from_svg_path(
                path.attribute("d").ok_or("a dot path without data")?,
            )?)?);
        }
    }
    Ok(found)
}
