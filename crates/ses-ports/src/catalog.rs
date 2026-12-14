//! Product data a project sizes from (ADR 0053).
//!
//! The library suite stores it and implements [`CatalogRead`]. A calculator
//! or another suite reads the trait and never names that suite. The numbers
//! are the graph records; the original file is opened only when someone asks.

use serde::{Deserialize, Serialize};

use crate::error::SesResult;
use crate::node::NodeRef;

/// One published number, kept as text so `9.50` is not rounded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogQuantity {
    pub name: String,
    pub amount: String,
    pub unit: String,
}

/// A product stated by one library document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogProduct {
    pub id: NodeRef,
    pub version: u64,
    pub document: NodeRef,
    pub designation: String,
    /// Printed page or table the numbers were taken from. Empty until filled in.
    pub page: String,
    /// Kind path (`member/beam`) when the product is a kind in the library.
    pub kind: String,
    pub quantities: Vec<CatalogQuantity>,
}

/// Read catalog rows. Callers enforce their own permission first: this trait
/// does not know who is asking.
pub trait CatalogRead: Send + Sync {
    /// Products stated by documents filed on `project`.
    fn products_for(&self, project: NodeRef) -> SesResult<Vec<CatalogProduct>>;

    /// The product this thing is sized from, if one was chosen.
    fn sizing_of(&self, thing: NodeRef) -> SesResult<Option<CatalogProduct>>;
}
