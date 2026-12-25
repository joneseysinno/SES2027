//! Which drafting screen is open, as the last segment of its path
//! (`/projects/{p}/drafting/{view}`). The project tree links to these, so
//! the tree is the department's navigation and the top of each screen is
//! left for commands (aj 2026-12-17).
//!
//! A view names a thing by its graph node, never by its name: the tree only
//! offers this project's things, and a screen asked for something that is
//! not in this project shows nothing of it.

use std::fmt;
use std::str::FromStr;

use ses_ports::NodeRef;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DraftView {
    /// The building's sheets, from before the model was drawn in 3D. Kept,
    /// and out of the project tree (ADR 0187).
    Sheets,
    /// The structural sheets a drawing set makes, and the set flat.
    Read,
    /// Check a drawing set where its sheets hang in the model (ADR 0190).
    Check(NodeRef),
    /// The building in the 3D window.
    Building,
    /// The model: everything drawn, in one window (the drafting home).
    Model,
    /// What a read drawing set built, in the 3D window.
    Set(NodeRef),
    /// A design made from scratch, in the 3D window.
    Design(NodeRef),
    /// A drawing made by pulling, in the 3D window (ADR 0128).
    Drawing(NodeRef),
    /// The field assemblies screen (start one when there are none).
    Assemblies,
    /// One field assembly: field view, ledger and sections.
    Assembly(NodeRef),
    /// One field assembly in the 3D window.
    AssemblyIn3d(NodeRef),
}

impl DraftView {
    /// Whether this view is drawn by the 3D window. All of them share one
    /// window, so moving between them swaps the scene instead of starting
    /// the GPU again.
    pub fn in_window(self) -> bool {
        matches!(
            self,
            Self::Building | Self::Model | Self::Check(_) | Self::Set(_) | Self::Design(_) | Self::Drawing(_) | Self::AssemblyIn3d(_)
        )
    }
}

impl fmt::Display for DraftView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sheets => write!(f, "sheets"),
            Self::Read => write!(f, "read"),
            Self::Building => write!(f, "building"),
            Self::Model => write!(f, "model"),
            Self::Check(id) => write!(f, "check-{id}"),
            Self::Set(id) => write!(f, "set-{id}"),
            Self::Design(id) => write!(f, "design-{id}"),
            Self::Drawing(id) => write!(f, "drawing-{id}"),
            Self::Assemblies => write!(f, "assemblies"),
            Self::Assembly(id) => write!(f, "assembly-{id}"),
            Self::AssemblyIn3d(id) => write!(f, "assembly3d-{id}"),
        }
    }
}

impl FromStr for DraftView {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let node = |rest: &str| rest.parse::<NodeRef>().map_err(|_| ());
        Ok(match s {
            "sheets" => Self::Sheets,
            "read" => Self::Read,
            "building" => Self::Building,
            "" | "model" => Self::Model,
            "assemblies" => Self::Assemblies,
            _ => {
                if let Some(r) = s.strip_prefix("check-") {
                    Self::Check(node(r)?)
                } else if let Some(r) = s.strip_prefix("set-") {
                    Self::Set(node(r)?)
                } else if let Some(r) = s.strip_prefix("design-") {
                    Self::Design(node(r)?)
                } else if let Some(r) = s.strip_prefix("drawing-") {
                    Self::Drawing(node(r)?)
                } else if let Some(r) = s.strip_prefix("assembly3d-") {
                    Self::AssemblyIn3d(node(r)?)
                } else if let Some(r) = s.strip_prefix("assembly-") {
                    Self::Assembly(node(r)?)
                } else {
                    return Err(());
                }
            }
        })
    }
}

/// The path of a drafting view in a project.
pub fn view_path(project: &str, view: DraftView) -> String {
    format!("/projects/{project}/drafting/{view}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_read_back_from_their_paths() {
        let n: NodeRef = "20.31e47f0a4c8cb0dc49757e39c772e4d4".parse().unwrap();
        for v in [
            DraftView::Sheets,
            DraftView::Read,
            DraftView::Building,
            DraftView::Model,
            DraftView::Assemblies,
            DraftView::Set(n),
            DraftView::Check(n),
            DraftView::Design(n),
            DraftView::Drawing(n),
            DraftView::Assembly(n),
            DraftView::AssemblyIn3d(n),
        ] {
            assert_eq!(v.to_string().parse::<DraftView>(), Ok(v), "{v}");
        }
        assert_eq!(
            view_path("p1", DraftView::Model),
            "/projects/p1/drafting/model"
        );
        assert!("assembly-nonsense".parse::<DraftView>().is_err());
        assert!("parts".parse::<DraftView>().is_err());
    }
}
