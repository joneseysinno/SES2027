//! Layout containers every screen is built from.
//!
//! A suite owns a ribbon of its pages and a stage that holds one or more
//! pages. A page holds pods; a pod holds fields, a table, or commands.

mod button;
mod commands;
mod fields;
mod live;
mod page;
mod pod;
mod ribbon;
mod ribbon_button;
mod ribbon_group;
mod ribbon_link;
mod row;
mod stage;
mod suite;
mod table;

pub use button::{Button, button_class};
pub use commands::Commands;
pub use fields::Fields;
pub use live::{bump_generation, use_page_generation, use_sheet};
pub use page::Page;
pub use pod::Pod;
pub use ribbon::Ribbon;
pub use ribbon_button::RibbonButton;
pub use ribbon_group::RibbonGroup;
pub use ribbon_link::RibbonLink;
pub use row::Row;
pub use stage::Stage;
pub use suite::Suite;
pub use table::Table;
