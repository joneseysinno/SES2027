//! Ports shared by every SES suite.
//!
//! A suite depends on this crate and on nothing from any sibling suite. The
//! server binary is the composition root that hands each suite the trait
//! objects it needs.

pub mod auth;
pub mod billing;
pub mod blobs;
pub mod building;
pub mod catalog;
pub mod cbor;
pub mod changes;
pub mod cite;
pub mod describe;
pub mod directory;
pub mod error;
pub mod evidence;
pub mod files;
pub mod focus;
pub mod fmt;
pub mod graph;
pub mod lens;
pub mod members;
pub mod migrate;
pub mod node;
pub mod office;
pub mod readings;
pub mod roles;
pub mod shared;
pub mod suite;
pub mod shape;
pub mod systems;
pub mod things;
pub mod walls;
pub mod work;

#[cfg(feature = "client")]
pub mod client;
#[cfg(feature = "server")]
pub mod http;

pub use billing::{ActivityLog, BillableLine, BillableTime, Draw, line_amount};
pub use building::{BuildingSource, NoBuilding, SurfaceLoads};
pub use catalog::{CatalogProduct, CatalogQuantity, CatalogRead};
#[cfg(feature = "server")]
pub use changes::{LedgerFeed, MayRead};
pub use changes::{Change, ChangesDto, Doc, DocsOf, Documents, Scope};
pub use directory::{PersonDirectory, ProjectInfo, ProjectLookup};
pub use error::{SesError, SesResult};
pub use evidence::{Piece, Proof, RequestDecl, RequestTarget, SignalDecl, SignalSource, SignalState};
pub use files::{FileAbout, KeptFile, NoFiles, ProjectFiles};
pub use graph::{
    Edge, EdgeId, Endpoint, Graph, GraphError, GraphExt, GraphResult, Guard, HistoryClaim, NewEdge,
    Commits, Op, Record, Stamp, Derived, Tag, at_one_moment,
};
pub use node::{NodeRef, SpaceDecl, spaces};
pub use roles::{Principal, Role};
pub use shared::{ExpectVersion, ProjectSummary};
pub use suite::{NavItem, ProjectSection, SuiteMeta};
pub use shape::{NoShape, ShapeSource};
pub use systems::{BuildingSystem, NoSystems, SystemFunction, SystemSource, SystemThing};
pub use things::{FlowEdge, OPENINGS, Slot, SlotFeed, ThingAbout, ThingRead, ThingReader, Supplied};
pub use members::{Marked, MemberCheck, MemberChecks, MemberSheet, MemberSheets, NoMemberChecks, SizeChoice, Sizes};
pub use walls::{CornerStraps, Hold, NoWallChecks, WallCheck, WallChecks, WallHole};
pub use work::{
    CorrectTime, EditTimer, LogTime, NewWorkTask, Prepared, ProjectAccess, ProjectBasics, ProjectWork,
    RENAMED_WORK, SavedTime, Segment, StartTimer, StopTimer, TaskChange, TaskTime, TimeRevision, TimeSource,
    TimerDto, TimerOutcome, WorkTag, WorkTask, current_work_name, same_work, segments_elapsed,
};

/// Milliseconds since the Unix epoch, used for every stored timestamp.
pub fn now_ms() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
