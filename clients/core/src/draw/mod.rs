//! Drawing on the user's screen (`x-draw` in
//! `protocol/freefall-protocol.v1.json`), pure: what a draw line says and
//! whether it may be shown, and what is on the screen now. A drawing never acts
//! and never asks for a secret.

pub mod answer;
pub mod board;
mod parse;
pub mod place;
pub mod text;

pub use parse::{is_draw, parse};

pub const MAX_LABEL: usize = 120;
pub const MAX_CARD: usize = 600;
pub const MAX_ANSWER: usize = 4000;
pub const MAX_STROKE_POINTS: usize = 48;
pub const MAX_INK_MOVES: usize = 64;
/// The lowest alpha a colour may have: no mark is nearly invisible.
pub const MIN_ALPHA: u8 = 0x40;

/// A place in the frame, in its pixels.
pub type Point = (i64, i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Box,
    /// Drawn as [`Shape::Box`].
    Highlight,
    Circle,
    Ellipse,
    Line,
    Arrow,
    /// A smooth line through its points.
    Stroke,
    /// A badge with this number.
    Step(u8),
    /// A tag of one line.
    Label,
    /// A card of a few lines.
    Card,
    /// Words without a frame.
    Text,
    /// Ink, drawn at a pace.
    Pen,
    /// The same, wide and see-through.
    Marker,
    /// The written answer.
    Answer,
}

/// Where a drawing goes. Everything but an element is inside the frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// `#N` of the turn's table: where that element is when it is drawn.
    Element(u32),
    At(Point),
    /// X Y W H.
    Area([i64; 4]),
    Circle(Point, i64),
    /// Two points or more. Of ink: where the pen goes, not its moves.
    Path(Vec<Point>),
    /// An answer without a place.
    Anywhere,
}

/// Red, green, blue, alpha.
pub type Color = [u8; 4];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing {
    pub shape: Shape,
    pub place: Place,
    /// The label, or the text of a label, card, text and answer.
    pub text: Option<String>,
    /// A later drawing with the same id replaces this one.
    pub id: Option<String>,
    pub color: Option<Color>,
    /// The name of an SF Symbol. Never the mark of Apple.
    pub icon: Option<String>,
    /// 1 to 24 points.
    pub width: Option<u8>,
    /// Points a second, for ink and strokes.
    pub speed: Option<u16>,
    /// An arrow without its curve.
    pub straight: bool,
    /// It stays until it is erased.
    pub keep: bool,
}

impl Drawing {
    /// Without any option.
    pub fn new(shape: Shape, place: Place, text: Option<String>) -> Self {
        Drawing {
            shape,
            place,
            text,
            id: None,
            color: None,
            icon: None,
            width: None,
            speed: None,
            straight: false,
            keep: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DrawLine {
    Draw(Drawing),
    Erase(String),
    EraseArea([i64; 4]),
    Clear,
}
