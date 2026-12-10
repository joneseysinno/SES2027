//! What a suite says about its nodes and links lives in
//! `ses_ports::describe`, so suites can describe themselves without
//! depending on the editor.

pub use ses_ports::describe::{
    AxisDecl, Badge, GraphPart, GraphSource, LinkDecl, NodeInfo, PortInfo, Tone, offer,
};
