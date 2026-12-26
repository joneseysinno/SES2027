//! Desktop screens for the planning suite: the template library and editor,
//! starting a project from a template, a project's plan (board, list, people
//! and timeline views), and each person's own work across projects.

mod corner;
mod flow;
mod frame;
mod my_work;
mod new_project;
mod plan;
mod review;
mod task_editor;
mod template;
mod templates;
mod time_log;
mod timer;
mod tree;
mod widgets;
mod workflow;

pub use corner::{Corner, now_on};
pub use frame::{PlanFrame, PlanningFrame};
pub use my_work::MyWorkPage;
pub use new_project::{NewFromTemplatePage, NewPlannedProjectPage};
pub use plan::ProjectPlanPage;
pub use review::{ReviewDeskPage, ReviewPage};
pub use template::TemplatePage;
pub use templates::TemplatesPage;
pub use timer::{TimerBar, TimerState, provide_timer, use_timer};
pub use tree::PlanTree;
