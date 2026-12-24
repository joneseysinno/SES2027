//! Drawing in the 3D window (ADR 0128).
//!
//! There is one verb, **pull**. A pulled point is a line, a pulled line is
//! a face, a pulled face is a solid. A profile from the AISC library is a
//! face that is already drawn.
//!
//! A drawing is a graph. Each piece is one node and one record: its
//! profile, how far it was pulled, and which face of which other piece it
//! sits on. No piece holds a position; [`Drawing::frames`] works positions
//! out by walking the relations. What a piece looks like is a handful of
//! distance fields ([`Profile::edges`]), so nothing here makes a mesh:
//! the window marches the fields, and [`Measure`] integrates them.
//!
//! * [`profile`]: AISC shapes and drawn outlines as distance fields, and
//!   their area, centroid and inertia.
//! * [`drawing`]: the pieces, their faces, what sits on what.
//! * [`keep`]: why a piece is where it is on its face.
//! * [`line`]: lining up with another piece.
//! * [`sets`]: rows, and pieces of one length.
//! * [`upto`]: ends that run up to another piece.
//! * [`detail`]: how two faces join, used wherever they meet.
//! * [`view`]: cameras held to a face or a detail.
//! * [`session`]: mouse and keys to pulls. No GPU, no DOM.

pub mod detail;
pub mod drawing;
pub mod field;
pub mod keep;
pub mod line;
pub mod profile;
pub mod session;
pub mod sets;
pub mod upto;
pub mod view;

pub use detail::{Detail, Edit};
pub use drawing::{Drawing, FaceId, On, Piece, Shape};
pub use profile::{Measure, Profile, SdfEdge};
pub use field::Field;
pub use keep::{Keep, Kept};
pub use line::Part;
pub use sets::{Common, Set};
pub use view::{Holds, Lens, View};
pub use session::{Blank, Choice, Phrase, Session, Tag, TagKind, Tool};
