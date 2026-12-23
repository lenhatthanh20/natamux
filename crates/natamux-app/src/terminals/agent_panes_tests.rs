//! Where the Agents grid draws its empty state. No `use super::*` here: the parent imports
//! `Borrow`, and `#[gpui::test]` does not compile with that trait in scope.

use gpui::TestAppContext;
use ui::prelude::*;

use super::AgentPanes;
use crate::app::test_views;

#[gpui::test]
fn the_empty_state_is_in_the_middle(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_app(cx, |dashboard, _, cx| {
        cx.new(|cx| AgentPanes::new(dashboard, cx))
    });
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_agent_panes(Some(vec![]), cx);
    });
    cx.run_until_parked();
    let state = cx.debug_bounds("empty-state").expect("no empty state");
    let width = cx.update(|window, _| window.viewport_size().width);
    let off = f32::from(state.center().x) - f32::from(width) / 2.;
    assert!(off.abs() < 1., "{off} px from the middle");
}
