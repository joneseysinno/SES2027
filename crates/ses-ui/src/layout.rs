//! Layout containers every screen is built from.
//!
//! A suite owns a ribbon of its pages and a stage that holds one or more
//! pages. Pages sit side by side when the stage is wide enough; otherwise
//! the closed page is a tab on the right (ADR 0055). A page scrolls. A pod
//! grows with its content. Analysis sheets stack that content and center
//! inputs (`Wide`, `Inputs`); other suites still use [`Row`] and [`Fields`].

mod button;
mod commands;
mod deck;
mod fields;
mod live;
mod menu_bar;
mod page;
mod pod;
mod ribbon;
mod ribbon_button;
mod ribbon_group;
mod ribbon_link;
mod ribbon_menu;
mod row;
mod stage;
mod suite;
mod table;

pub use button::{Button, button_class};
pub use commands::Commands;
pub use deck::Deck;
pub use fields::Fields;
pub use live::{bump_generation, use_page_generation, use_sheet};
pub use menu_bar::MenuBar;
pub use page::Page;
pub use pod::{Inputs, Pod, Wide};
pub use ribbon::Ribbon;
pub use ribbon_button::RibbonButton;
pub use ribbon_group::RibbonGroup;
pub use ribbon_link::RibbonLink;
pub use ribbon_menu::{RibbonMenu, RibbonMenuItem};
pub use row::Row;
pub use stage::Stage;
pub use suite::Suite;
pub use table::Table;
