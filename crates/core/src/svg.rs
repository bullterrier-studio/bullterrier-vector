//! `Drawing::from_svg`: an SVG file read into a drawing that keeps its ids, classes and groups as attributes.

mod affine;
mod css;
mod doctype;
mod gradient;
mod shapes;
mod style;
mod text;

use self::affine::Affine;
use self::shapes::Failure;
use self::style::{Ink, Painting};
use crate::limits::{MAX_DOCUMENT_BYTES, MAX_SEGMENTS, MAX_SVG_DEPTH, MAX_SVG_ELEMENTS, MAX_SVG_NODES};
use crate::{Color, Drawing, Error, Font, Paint, Path, Rect, Shape, Stroke};
use roxmltree::{Document, Node, ParsingOptions};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The namespace every element read is in.
const NAMESPACE: &str = "http://www.w3.org/2000/svg";

/// The elements that draw one shape.
const SHAPES: [&str; 7] = ["path", "rect", "circle", "ellipse", "line", "polyline", "polygon"];

/// The elements that draw nothing where they stand and are skipped with what is inside them: what describes the
/// document, and what is only used (by `use`, a paint, a clip or a filter, each of which is read or refused where it is
/// used, not where it is defined).
const NOT_CONTENT: [&str; 13] = [
    "title",
    "desc",
    "metadata",
    "defs",
    "style",
    "symbol",
    "linearGradient",
    "radialGradient",
    "pattern",
    "clipPath",
    "mask",
    "filter",
    "marker",
];

/// What every element read looks things up in: what the caller gave, the document's sheet and its ids.
struct Context<'a, 'i> {
    options: &'a SvgOptions,
    sheet: css::Sheet,
    ids: BTreeMap<&'a str, Node<'a, 'i>>,
    /// The segments flattened so far, which `MAX_SEGMENTS` bounds for the whole file.
    segments: std::cell::Cell<usize>,
    /// The elements read so far, copies placed by `use` and `clipPath`s included.
    elements: std::cell::Cell<usize>,
}

impl Context<'_, '_> {
    /// `path` as `here` fills it: under the even-odd rule, the region that rule leaves (see [`Path::even_odd`]).
    fn filled(&self, path: Path, node: Node<'_, '_>, here: &Inherited) -> Result<Path, Error> {
        if !(if here.in_clip {
            here.painting.clip_even_odd
        } else {
            here.painting.even_odd
        }) {
            return Ok(path);
        }
        path.even_odd(EVEN_ODD_TOLERANCE, &mut |count| {
            let spent = self.segments.get().saturating_add(count);
            self.segments.set(spent);
            if spent > MAX_SEGMENTS {
                return Err(refuse(
                    node,
                    format!("has more than MAX_SEGMENTS {MAX_SEGMENTS} segments under fill-rule=\"evenodd\""),
                ));
            }
            Ok(())
        })
        .map_err(|error| refuse(node, error.reason()))
    }
}

/// How far, in design pixels, the straight edges of a shape filled by the even-odd rule may stray from its curves.
// constant: the tolerance of the booleans (`Path.resolve`), below any visible effect
const EVEN_ODD_TOLERANCE: f64 = 0.01;

/// What the caller gives [`Drawing::from_svg_with`] for what an SVG names but does not hold: the colour `currentColor`
/// stands for and the fonts its `<text>` is set in.
///
/// ```text
/// let options = SvgOptions::new().color(Color::WHITE).font("Figtree", &figtree);
/// let logo = Drawing::from_svg_with(&text, &options)?;
/// ```
#[derive(Clone, Default)]
pub struct SvgOptions {
    color: Option<Color>,
    fonts: BTreeMap<String, Font>,
}

impl SvgOptions {
    /// No colour and no fonts: what [`Drawing::from_svg`] reads with.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// These options with `currentColor` meaning `color` wherever the file does not set its own `color`.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// These options with `font` set in the place of the `font-family` `family`, matched by name as the file writes it
    /// (case as written, quotes taken off). The font is drawn as it is: its weight and style are the caller's choice of
    /// file, and `font-weight` and `font-style` are not looked at.
    #[must_use]
    pub fn font(mut self, family: impl Into<String>, font: &Font) -> Self {
        self.fonts.insert(family.into(), font.clone());
        self
    }
}

/// What an element inherits from the elements round it.
#[derive(Clone)]
struct Inherited {
    ctm: Affine,
    painting: Painting,
    /// The ids of the groups round it, joined by `/`.
    group: Option<String>,
    /// The `use` and `clipPath` elements it is inside, so that one placing or clipping itself is found.
    placing: Vec<roxmltree::NodeId>,
    /// The opacity of the groups round it that draw nothing else, which fades it as they would fade it as one picture.
    fade: f64,
    /// The regions that cut it, each in the design frame (a `clip-path` on it or on a group round it).
    clips: Vec<Arc<Drawing>>,
    /// How many clip paths deep it is, which `MAX_CLIP_NESTING` bounds.
    clip_depth: usize,
    /// Whether it belongs to a `clipPath`, which is filled by `clip-rule` and has no stroke.
    in_clip: bool,
}

/// How many clip paths may be inside one another's `clip-path`: editors write one or two.
// constant: each level is a recursion of the reader, so the depth is a promise about stack bytes (`MAX_DEPTH` is the
// drawing's), and none writes more than a few
const MAX_CLIP_NESTING: usize = 8;

/// The error of a document with more than `MAX_SVG_ELEMENTS` elements, or more nodes than `MAX_SVG_NODES`.
fn too_many_elements() -> Error {
    Error::parameter(
        "svg",
        format!(
            "holds more than MAX_SVG_ELEMENTS {MAX_SVG_ELEMENTS} elements (the text and comments between them count \
             toward MAX_SVG_NODES {MAX_SVG_NODES})"
        ),
    )
}

/// How an element reads in an error: its name, and its id if it has one.
fn describe(node: Node<'_, '_>) -> String {
    match node.attribute("id") {
        Some(id) => format!("<{} id=\"{id}\">", node.tag_name().name()),
        None => format!("<{}>", node.tag_name().name()),
    }
}

fn refuse(node: Node<'_, '_>, message: impl std::fmt::Display) -> Error {
    Error::parameter("svg", format!("{} {message}", describe(node)))
}

/// What to do instead, for an element that is not read.
fn instead(name: &str) -> &'static str {
    match name {
        "svg" => "nested svg elements are not read",
        "text" => "convert the text to outlines",
        _ => "only svg, g, use, text and the shapes are read",
    }
}

/// The element a `use` places, to be read as if it stood where the `use` is: inside a group named by the `use`'s id,
/// moved by its `x` and `y`.
///
/// # Errors
/// The `use` has no `href` to an element of this document, places something that is not drawn or itself, or has
/// opacity (a group's, which fades its content as one picture).
fn placed<'a, 'i>(
    node: Node<'a, 'i>,
    depth: usize,
    parent: &Inherited,
    context: &Context<'a, 'i>,
) -> Result<(Node<'a, 'i>, usize, Inherited), Error> {
    let link = node
        .attribute("href")
        .or_else(|| node.attribute(("http://www.w3.org/1999/xlink", "href")))
        .ok_or_else(|| refuse(node, "needs href"))?;
    let target = link
        .strip_prefix('#')
        .and_then(|id| context.ids.get(id))
        .ok_or_else(|| refuse(node, format!("places {link}, which is not an element of this file")))?;
    let name = target.tag_name().name();
    if name == "symbol" || NOT_CONTENT.contains(&name) || (name == "svg" && target.parent_element().is_some()) {
        return Err(refuse(
            node,
            format!("places <{name}>, which is not read: place the shapes or a g"),
        ));
    }
    if parent.placing.contains(&node.id()) {
        return Err(refuse(node, "places itself, directly or through what it places"));
    }
    let (mut inside, opacity) = inherit(node, parent, context)?;
    inside.fade *= grouped(node, opacity, *target, context)?;
    let offset = |name: &str| -> Result<f64, Error> {
        node.attribute(name).map_or(Ok(0.0), |text| {
            text.trim_end_matches("px")
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .ok_or_else(|| refuse(node, format!("has {name}=\"{text}\": it is a number of pixels")))
        })
    };
    inside.ctm = inside.ctm.after(Affine::translate(offset("x")?, offset("y")?));
    inside.group = match (parent.group.clone(), node.attribute("id").filter(|id| !id.is_empty())) {
        (Some(outer), Some(id)) => Some(format!("{outer}/{id}")),
        (None, Some(id)) => Some(id.to_owned()),
        (outer, None) => outer,
    };
    inside.placing.push(node.id());
    Ok((*target, depth + 1, inside))
}

impl Drawing {
    /// The drawing an SVG document describes: one shape for each `path`, `rect`, `circle`, `ellipse`, `line`,
    /// `polyline` and `polygon`, in document order, with the `id`, `class` and `group` attributes of the elements, so
    /// that a part of a logo is picked by name:
    ///
    /// ```text
    /// let logo = Drawing::from_svg(&text)?;
    /// let ring = logo.only(Select::new().attribute("id", "ring"));
    /// ```
    ///
    /// A shape has `id` and `class` as written on its element, and `group`, the ids of the `g` elements round it from
    /// the outside in, joined by `/` (`logo/mark`); a group without an id adds nothing, and an attribute the element
    /// lacks is absent. `only(group="logo")` matches exactly: a shape in `logo/mark` is not in it, and `class="st0 st1"` is selected by
    /// the whole text `"st0 st1"`, not by `"st0"`. Every shape also has its `index` and, as any stack writes it, `order`.
    ///
    /// The `viewBox` is the drawing's size (without one, `width` and `height` in pixels), shapes are moved so that its
    /// corner is the origin, and `transform`s (`matrix`, `translate`, `scale`, `rotate`, `skewX`, `skewY`) are worked
    /// into the points. `fill` (black unless set), `fill-opacity`, `stroke` (none unless set), `stroke-opacity`,
    /// `stroke-width`, `stroke-linejoin`, `stroke-linecap`, `stroke-miterlimit` and `fill-rule`, as presentation
    /// attributes, in a `<style>` sheet of `.class`, `#id` and element rules, or in `style`, are handed down groups;
    /// `opacity` is read on shapes (and on a group or `use` that draws one). Colours are `#rgb`, `#rrggbb`, `#rrggbbaa`,
    /// `none`, `currentColor`, the 17 basic names and `url(#id)` of a linear or radial gradient; `clip-path` of a
    /// `clipPath` of shapes cuts what it is on. Lengths are plain numbers or pixels. `use` places an element of the file where
    /// it stands (as a group named by the `use`'s id), a `<!DOCTYPE>` whose entities hold plain text is read, and
    /// `<text>` is set as outlines in the font [`SvgOptions::font`] gives. `fill-rule="evenodd"` makes the shape the
    /// region that rule leaves, so each verb sees it. `title`, `desc`, `metadata`, comments, `defs` and the elements
    /// that only define (gradients, `clipPath`, `symbol`...), elements of other namespaces (an editor's own) and
    /// attributes that change nothing drawn are skipped.
    ///
    /// Every imported shape has a fill, so `.stroke(..)` alone leaves it showing. To outline everything, clear the fill
    /// first: `logo.fill(Color::NONE).stroke(colour)`; to keep some fills, take those out with `only`/`without` and
    /// join them again.
    ///
    /// What is not read is an error that names the element or the attribute and what to do instead, never dropped:
    /// patterns, `mask`, `filter`, markers, dashes, `paint-order`, `vector-effect`, `transform-origin`,
    /// `text` with no font for its family, `textPath`, `image`, `<?xml-stylesheet?>`, a `transform` in `style`, nested
    /// `svg`, `opacity` on a `g`, lengths in other units, a stroke under a transform that stretches one way (the stroke
    /// cannot follow it), unequal `rx` and `ry`, a gradient with a `spreadMethod` other than `pad`, a focal point or
    /// an ellipse, and `currentColor` where no colour is given.
    ///
    /// # Errors
    /// [`Error::Parameter`] naming `svg`: the text is not XML, not an SVG document, longer than `MAX_DOCUMENT_BYTES`
    /// (16 MiB), holds more than `MAX_SVG_ELEMENTS` (20,000) elements (a `use` counts the elements it places) or
    /// nests them past `MAX_SVG_DEPTH` (128), has something that is not read (above), or a value a shape refuses.
    pub fn from_svg(text: &str) -> Result<Self, Error> {
        Self::from_svg_with(text, &SvgOptions::new())
    }

    /// [`Drawing::from_svg`] given what the file names but does not hold: the colour of `currentColor` and the fonts of
    /// its `<text>` (`SvgOptions`).
    ///
    /// # Errors
    /// As [`Drawing::from_svg`]; `currentColor` with no colour given and `<text>` with no font for its `font-family`
    /// are refused, naming what to give.
    pub fn from_svg_with(text: &str, options: &SvgOptions) -> Result<Self, Error> {
        if text.len() > MAX_DOCUMENT_BYTES {
            return Err(Error::parameter(
                "svg",
                format!("is {} bytes, past MAX_DOCUMENT_BYTES {MAX_DOCUMENT_BYTES}", text.len()),
            ));
        }
        doctype::check_entities(text)?;
        let parsing = ParsingOptions {
            allow_dtd: true,
            nodes_limit: MAX_SVG_NODES,
            ..ParsingOptions::default()
        };
        let document = Document::parse_with_options(text, parsing).map_err(|error| match error {
            roxmltree::Error::NodesLimitReached => too_many_elements(),
            other => Error::parameter("svg", format!("is not XML: {other}")),
        })?;
        let root = svg_root(&document)?;
        let context = Context {
            options,
            sheet: css::Sheet::read(root).map_err(|why| Error::parameter("svg", format!("<style> {why}")))?,
            ids: document
                .descendants()
                .filter(Node::is_element)
                .filter_map(|node| node.attribute("id").map(|id| (id, node)))
                .rev()
                .collect(),
            segments: std::cell::Cell::new(0),
            elements: std::cell::Cell::new(0),
        };
        let Frame {
            left,
            top,
            width,
            height,
        } = frame(root)?;
        let items = walk(
            vec![(
                root,
                1,
                Inherited {
                    ctm: Affine::translate(-left, -top),
                    painting: Painting {
                        color: options.color,
                        ..Painting::default()
                    },
                    group: None,
                    placing: Vec::new(),
                    fade: 1.0,
                    clips: Vec::new(),
                    clip_depth: 0,
                    in_clip: false,
                },
            )],
            &context,
        )?;
        let drawing = Self::new(items).with_size(width, height);
        match drawing.error() {
            Some(error) => Err(Error::parameter("svg", format!("cannot be drawn: {}", error.reason()))),
            None => Ok(drawing),
        }
    }
}

/// The drawings of the elements `pending` (an element, its depth and what it inherits) and everything inside them, in
/// document order.
fn walk<'a, 'i>(
    mut pending: Vec<(Node<'a, 'i>, usize, Inherited)>,
    context: &Context<'a, 'i>,
) -> Result<Vec<Drawing>, Error> {
    let mut items = Vec::new();
    while let Some((node, depth, parent)) = pending.pop() {
        context.elements.set(context.elements.get() + 1);
        if context.elements.get() > MAX_SVG_ELEMENTS {
            return Err(too_many_elements());
        }
        if depth > MAX_SVG_DEPTH {
            return Err(refuse(node, format!("is nested past MAX_SVG_DEPTH {MAX_SVG_DEPTH}")));
        }
        let name = node.tag_name().name();
        if node.tag_name().namespace() != Some(NAMESPACE) || NOT_CONTENT.contains(&name) {
            continue;
        }
        if name == "use" {
            pending.push(placed(node, depth, &parent, context)?);
            continue;
        }
        let is_group = name == "g" || (name == "svg" && depth == 1);
        if !is_group && !SHAPES.contains(&name) && name != "text" {
            return Err(refuse(node, format!("is not read: {}", instead(name))));
        }
        let (mut inherited, opacity) = inherit(node, &parent, context)?;
        if is_group {
            inherited.fade *= grouped(node, opacity, node, context)?;
            if name == "g" {
                inherited.group = match (parent.group, node.attribute("id").filter(|id| !id.is_empty())) {
                    (Some(outer), Some(id)) => Some(format!("{outer}/{id}")),
                    (None, Some(id)) => Some(id.to_owned()),
                    (outer, None) => outer,
                };
            }
            for child in node.children().filter(Node::is_element).rev() {
                pending.push((child, depth + 1, inherited.clone()));
            }
        } else if name == "text" {
            items.extend(text::drawn(node, &inherited, opacity, context)?);
        } else {
            items.push(drawn(node, &inherited, opacity, context)?);
        }
    }
    Ok(items)
}

/// What `opacity` on `node`, a group or a `use` of `holds`, fades what it holds by: the opacity itself where it holds
/// at most one shape (fading one shape is the same as fading a picture of it), and an error where it holds more.
fn grouped(node: Node<'_, '_>, opacity: f64, holds: Node<'_, '_>, context: &Context<'_, '_>) -> Result<f64, Error> {
    if opacity.total_cmp(&1.0).is_eq() || drawn_shapes(holds, context) < 2 {
        return Ok(opacity);
    }
    Err(refuse(
        node,
        "has opacity: a group's opacity fades it as one picture, which is not read for more than one shape; set opacity on the shapes",
    ))
}

/// How many shapes `node` draws, counting no more than 2: a shape or text is one, a group its children, a `use` what it
/// places.
fn drawn_shapes(node: Node<'_, '_>, context: &Context<'_, '_>) -> usize {
    let mut found = 0;
    let mut pending = vec![node];
    // the walk of a file with a `use` that places itself ends here, and the reader refuses the file
    let mut steps = MAX_SVG_ELEMENTS;
    while let Some(next) = pending.pop() {
        steps -= 1;
        let name = next.tag_name().name();
        if steps == 0 || found > 1 {
            return 2;
        }
        match name {
            _ if NOT_CONTENT.contains(&name) => {}
            "use" => pending.extend(
                next.attribute("href")
                    .or_else(|| next.attribute(("http://www.w3.org/1999/xlink", "href")))
                    .and_then(|link| link.strip_prefix('#'))
                    .and_then(|id| context.ids.get(id))
                    .copied(),
            ),
            "g" | "svg" => pending.extend(next.children().filter(Node::is_element)),
            _ => found += 1,
        }
    }
    found.min(2)
}

/// The `svg` element of `document`.
///
/// # Errors
/// The document starts with a stylesheet instruction, or its root is not `svg` in the SVG namespace.
fn svg_root<'a, 'i>(document: &'a Document<'i>) -> Result<Node<'a, 'i>, Error> {
    if let Some(instruction) = document
        .root()
        .children()
        .find(|node| node.pi().is_some_and(|pi| pi.target == "xml-stylesheet"))
    {
        return Err(Error::parameter(
            "svg",
            format!(
                "starts with <?xml-stylesheet?> at byte {}: CSS stylesheets are not read; set fill and stroke on each element",
                instruction.range().start
            ),
        ));
    }
    let root = document.root_element();
    if root.tag_name().name() != "svg" || root.tag_name().namespace() != Some(NAMESPACE) {
        return Err(Error::parameter(
            "svg",
            format!(
                "starts with <{}>, not <svg xmlns=\"{NAMESPACE}\">",
                root.tag_name().name()
            ),
        ));
    }
    Ok(root)
}

/// The corner and the size of the frame of a drawing.
struct Frame {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

/// The corner and the size of the frame the `viewBox` of `root` gives, else the `width` and `height` in pixels.
fn frame(root: Node<'_, '_>) -> Result<Frame, Error> {
    let numbers = |name: &str, text: &str| -> Result<Vec<f64>, Error> {
        text.split(|c: char| c.is_whitespace() || c == ',')
            .filter(|word| !word.is_empty())
            .map(|word| {
                word.trim_end_matches("px")
                    .parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| refuse(root, format!("has {name}=\"{text}\": it is read as numbers of pixels")))
            })
            .collect()
    };
    if let Some(text) = root.attribute("viewBox") {
        return match numbers("viewBox", text)?.as_slice() {
            &[left, top, width, height] => Ok(Frame {
                left,
                top,
                width,
                height,
            }),
            _ => Err(refuse(
                root,
                format!("has viewBox=\"{text}\": it is min-x min-y width height"),
            )),
        };
    }
    let one = |name: &str| match root
        .attribute(name)
        .map(|text| numbers(name, text))
        .transpose()?
        .as_deref()
    {
        Some(&[value]) => Ok(value),
        _ => Err(refuse(root, "needs a viewBox, or a width and a height in pixels")),
    };
    Ok(Frame {
        left: 0.0,
        top: 0.0,
        width: one("width")?,
        height: one("height")?,
    })
}

/// What `node` inherits and sets, and its own opacity.
fn inherit(node: Node<'_, '_>, parent: &Inherited, context: &Context<'_, '_>) -> Result<(Inherited, f64), Error> {
    let declared = style::declared(
        node.attributes()
            .filter(|attribute| attribute.namespace().is_none())
            .map(|attribute| (attribute.name(), attribute.value())),
        &context.sheet.declarations(node),
        node.attribute("style"),
    )
    .map_err(|why| refuse(node, why))?;
    if let Some(why) = style::refusal(&declared) {
        return Err(refuse(node, why));
    }
    let painting = parent
        .painting
        .clone()
        .with(&declared)
        .map_err(|why| refuse(node, why))?;
    let opacity = style::opacity(&declared).map_err(|why| refuse(node, why))?;
    let own = match node.attribute("transform") {
        Some(text) => {
            Affine::parse(text).map_err(|why| refuse(node, format!("has transform=\"{text}\", which {why}")))?
        }
        None => Affine::IDENTITY,
    };
    let mut inherited = Inherited {
        ctm: parent.ctm.after(own),
        painting,
        group: parent.group.clone(),
        placing: parent.placing.clone(),
        fade: parent.fade,
        clips: parent.clips.clone(),
        clip_depth: parent.clip_depth,
        in_clip: parent.in_clip,
    };
    if let Some(value) = declared.get("clip-path").filter(|value| value.as_str() != "none") {
        let regions = clip_regions(value, node, &inherited, context)?;
        inherited.clips.extend(regions);
    }
    Ok((inherited, opacity))
}

/// The regions the `clip-path` `value` of `node` (which inherits `here`) cuts to, in the design frame: the shapes of
/// the `clipPath` it names, moved as `node` is, after the regions that cut that clip path.
///
/// # Errors
/// `value` is not `url(#id)` of a `clipPath` of this file, the `clipPath` is on the box (`clipPathUnits`), clips itself,
/// or is inside more than `MAX_CLIP_NESTING` others.
fn clip_regions(
    value: &str,
    node: Node<'_, '_>,
    here: &Inherited,
    context: &Context<'_, '_>,
) -> Result<Vec<Arc<Drawing>>, Error> {
    let id = style::reference(value).ok_or_else(|| {
        refuse(
            node,
            format!("has clip-path=\"{value}\": a clip is url(#id) of a clipPath of this file"),
        )
    })?;
    let clip = *context.ids.get(id).ok_or_else(|| {
        refuse(
            node,
            format!("has clip-path=\"{value}\", which is not an element of this file"),
        )
    })?;
    if clip.tag_name().name() != "clipPath" {
        return Err(refuse(
            node,
            format!(
                "has clip-path=\"{value}\", a <{}>: only a clipPath clips",
                clip.tag_name().name()
            ),
        ));
    }
    if let Some(units) = clip
        .attribute("clipPathUnits")
        .filter(|units| *units != "userSpaceOnUse")
    {
        return Err(refuse(
            node,
            format!(
                "is clipped by a clipPath with clipPathUnits=\"{units}\", which is not read: only userSpaceOnUse is"
            ),
        ));
    }
    if here.placing.contains(&clip.id()) {
        return Err(refuse(
            node,
            format!("is clipped by {} which clips itself", describe(clip)),
        ));
    }
    if here.clip_depth >= MAX_CLIP_NESTING {
        return Err(refuse(
            node,
            format!("is inside more than MAX_CLIP_NESTING {MAX_CLIP_NESTING} clip paths"),
        ));
    }
    // the region is made where the clipped element stands, alone: what clips that element does not cut the clip
    let mut base = here.clone();
    base.placing.push(clip.id());
    base.clip_depth += 1;
    base.in_clip = true;
    base.clips = Vec::new();
    base.group = None;
    let (mut inside, _) = inherit(clip, &base, context)?;
    // a clip path that is itself clipped cuts to both: its own cuts go beside it, as a second clip of the shape
    let mut regions = std::mem::take(&mut inside.clips);
    let start = clip
        .children()
        .filter(Node::is_element)
        .rev()
        .map(|child| (child, 2, inside.clone()))
        .collect();
    regions.push(Arc::new(Drawing::new(walk(start, context)?)));
    Ok(regions)
}

/// The drawing of the shape element `node`.
fn drawn(node: Node<'_, '_>, here: &Inherited, opacity: f64, context: &Context<'_, '_>) -> Result<Drawing, Error> {
    let path = shapes::outline(node).map_err(|failure| match failure {
        Failure::Message(why) => refuse(node, why),
        Failure::Path(error) => refuse(node, error.reason()),
    })?;
    let bounds = path.bounds().ok();
    let path: Path = path
        .map_points(|point| Ok(here.ctm.apply(point)))
        .map_err(|error| refuse(node, error.reason()))?;
    let mut shape = Shape::from_path(context.filled(path, node, here)?, 0);
    name(&mut shape, node, here);
    painted(&Drawing::from(shape), node, here, opacity, bounds, context)
}

/// `shape` with the `id` and `class` of `node` and the `group` it is in.
fn name(shape: &mut Shape, node: Node<'_, '_>, here: &Inherited) {
    let attributes = shape.attributes_mut();
    let text = |name: &str| {
        node.attribute(name)
            .filter(|value| !value.is_empty())
            .map(Arc::<str>::from)
    };
    attributes.id = text("id");
    attributes.class = text("class");
    attributes.group = here.group.as_deref().map(Arc::from);
}

/// `drawing` filled and stroked as `here` paints, at `opacity`; `bounds` is the box of what is painted, before its
/// transform, which a gradient on the box is laid on.
fn painted(
    drawing: &Drawing,
    node: Node<'_, '_>,
    here: &Inherited,
    opacity: f64,
    bounds: Option<Rect>,
    context: &Context<'_, '_>,
) -> Result<Drawing, Error> {
    let painting = &here.painting;
    let paint = |ink: &Ink, alpha: f64| -> Result<Paint, Error> {
        match ink {
            Ink::Color(color) => Ok(Paint::Color(style::faded(*color, alpha))),
            Ink::Gradient(id) => gradient::paint(id, node, here, bounds, alpha, context),
        }
    };
    let opacity = opacity * here.fade;
    let mut drawing = drawing.fill(paint(&painting.fill, painting.fill_opacity)?);
    if !here.in_clip && painting.stroke != Ink::Color(Color::NONE) && painting.stroke_width > 0.0 {
        let scale = here.ctm.even_scale().ok_or_else(|| {
            refuse(
                node,
                "has a stroke under a transform that stretches one way or skews, which a stroke cannot follow; draw it without the transform",
            )
        })?;
        drawing = drawing.stroke(
            Stroke::new(paint(&painting.stroke, painting.stroke_opacity)?)
                .width(painting.stroke_width * scale)
                .join(painting.join)
                .cap(painting.cap)
                .miter_limit(painting.miter_limit),
        );
    }
    if opacity.total_cmp(&1.0).is_ne() {
        drawing = drawing.opacity(opacity);
    }
    for region in &here.clips {
        drawing = drawing.clip(Drawing::clone(region));
    }
    match drawing.error() {
        Some(error) => Err(refuse(node, error.reason())),
        None => Ok(drawing),
    }
}
