//! Pieces of the project tree shown in the sidebar while a project is open.
//! Each suite draws its own department's branch with these.

mod empty;
mod group;
mod leaf;

pub use empty::TreeEmpty;
pub use group::TreeGroup;
pub use leaf::TreeLeaf;
