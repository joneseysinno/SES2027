//! The invoice suite's ribbon. The desktop wraps the global invoice routes and
//! each project's billing routes in this and passes the router's outlet as
//! `children`.

use dioxus::prelude::*;
use ses_ui::{
    Ribbon, RibbonGroup, RibbonLink, Stage, Suite, scoped_path, use_principal, use_project_scope,
    use_route_path,
};

use super::invoices_path;

/// All invoices and Hourly rate, for the global list or for one project
/// (decided by [`use_project_scope`]). An open invoice keeps All invoices
/// highlighted.
#[component]
pub fn BillingFrame(children: Element) -> Element {
    let me = use_principal();
    let scope = use_project_scope();
    let path = use_route_path();

    let list = invoices_path(scope);
    let rate = scoped_path(scope, "billing/rate", "/invoices/rates");
    let rate_active = path.trim_end_matches('/') == rate;
    // Everyone with billing access sees a project's rate; only billing staff
    // see the global rates page.
    let show_rate = scope.is_some() || me.can_manage_billing();

    // Inside a project the tree lists the invoices and the rate, so the
    // top bar carries no links there (aj 2026-12-17).
    if scope.is_some() {
        return rsx! {
            Suite {
                Stage { {children} }
            }
        };
    }
    rsx! {
        Suite {
            ribbon: rsx! {
                Ribbon {
                    RibbonGroup { label: "Invoices",
                        RibbonLink { to: list, label: "All invoices", active: !rate_active }
                        if show_rate {
                            RibbonLink { to: rate, label: "Rates", active: rate_active }
                        }
                    }
                }
            },
            Stage { {children} }
        }
    }
}
