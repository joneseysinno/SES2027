//! The system core.
//!
//! The app knows things, kinds, relationships, flows, types, roles, checks
//! and views. Whether a thing is one domain or another is data in a library,
//! never a type in this crate. Suites own views of things. They do not own
//! the things.
//!
//! The model does not touch storage. A kind library is imported through the
//! graph port ([`import`], [`import_seeds`]). The store of things is a later
//! step. See `docs/architecture/system.md` and decision 0037.

pub mod bigraph;
mod catalog;
mod flow;
mod flowrule;
pub mod formula;
mod group;
mod kind;
mod kindfile;
mod layout;
mod level;
mod place;
mod proto;
mod protofile;
mod reading;
mod spec;
mod systems;
mod thing;
mod typefile;
mod vocab;

pub use catalog::{
    IS_A, builtin, builtin_flow_rules, builtin_protos, builtin_systems, builtin_types, import, import_seeds,
    kind_node, load,
};
pub use flow::{Flow, Port, Quantity, Share, WavePlan, waves};
pub use flowrule::{FlowRule, derive_flows, parse_flow_rules, rederive_flows};
pub use group::{Group, GroupRule, Member, Number, Tolerance, group};
pub use kind::{Kind, KindRef, Library, RECT_FACES};
pub use kindfile::parse;
pub use layout::{ALONG, Line, MAX_MEMBERS, Made, Run, Side, Upright, along_is_y, axis_of, generate, place_run, prism, runs};
pub use level::Level;
pub use place::{places, FaceFrame, I3, M3, Pose, Solved, face_frame, solve};
pub use proto::{
    Generator, Join, Param, PortDef, ProtoRef, Protos, Prototype, Resolved, Rule, Said, Source,
    Use, ValueOf, Worth, inner_overrides, read_text, values_in, values_of,
};
pub use protofile::parse_protos;
pub use reading::{Read, Reading, read};
pub use spec::{Feed, Role, Type, ViewQuery, Worst, select};
pub use systems::{LevelWords, Pass, SystemKind, SystemLibrary, Walk, follow, parse_systems};
pub use thing::{Body, Constraint, Flag, Model, Place, Thing, ThingId};
pub use typefile::parse_types;
pub use vocab::{Legacy, Meaning, Word, declare, legacy, lookup};
