//! The pure-Rust core of bullterrier-vector, a typography-first vector graphics scripting library. The same inputs and
//! seed give the same look on every target, native or WebAssembly; the core reads no files, no clock and no
//! environment. For now it holds the geometry value [`Path`] (build it, write it as SVG path data, measure it, cut it,
//! move it, test points against it) and the start of drawings: a [`Drawing`] of a path draws [`Shape`]s, numbers a
//! drawing reads can be a [`Param`] or an [`Expr`] on Params, and [`Values`] gives them their values.

#![forbid(unsafe_code)]

mod drawing;
mod error;
mod expr;
mod field;
mod geometry;
mod json;
mod key;
mod limits;
mod lines;
mod math;
mod node;
mod noise;
mod output;
mod param;
mod path;
mod preset;
mod registry;
mod shape;
mod svg;
mod trace;
mod r#type;
mod values;

pub use drawing::{
    Along, Arch, Branch, Bulge, Dash, Deg, Drawing, Envelope, Halftone, Merge, Outline, Pivot, PlaceAlong, Rotate,
    ScaleBy, Select, Shadow, Slice, Stats, Stroke, ToneGiven, Twist, Wanted,
};
pub use error::Error;
pub use expr::{Expr, Random, Stagger, by_index, by_order};
pub use field::{Field, Flow, Hatch, Tidy};
pub use geometry::{Point, Rect, Scale};
pub use json::{Inputs, drawing_schema};
pub use lines::{Bands, Family, Rows, Stipple};
pub use node::{Arg, Domain, Kind, Literal, Reads, Role, Verb};
pub use noise::{NOISE_OCTAVES, NOISE_PHASE, NOISE_SEED, NOISE_WAVELENGTH, WOBBLE_AMPLITUDE, WOBBLE_WAVELENGTH};
pub use output::{Mesh, Plot, PlotUnit, Size, Window};
pub use param::{Param, Unit};
pub use path::{Path, Spacing};
pub use registry::verbs;
pub use shape::{
    Attributes, Blend, Cap, Color, Gradient, GradientKind, HalftoneStyle, Join, Mark, Paint, ShadowStyle, Shape,
    StrokeStyle, Style, Tone,
};
pub use svg::SvgOptions;
pub use trace::Trace;
pub use r#type::{Align, BoxMark, Characters, Content, Font, Marks, PointMark, Run, Text, characters, marks, text};
pub use values::{Value, Values};
