//! Fork: `layout.apply` with a `tab_id` whose leaves name that tab's live panes
//! rearranges those panes in place. The tab, its pane ids, processes and
//! scrollback stay; only the split tree is replaced. See FORK.md.
//!
//! Such a request may also name the tab's `workspace_id`. Upstream rejects
//! `tab_id` with `workspace_id` before touching anything, so a client that
//! sends both can never restart panes by reaching an upstream server.

use std::collections::HashSet;

use ratatui::layout::Direction;

use crate::api::schema::{
    LayoutApplyParams, LayoutNode, LayoutPane, ResponseResult, SplitDirection,
};
use crate::app::App;
use crate::layout::{valid_split_ratio, Node, PaneId, TileLayout};

use super::super::responses::{encode_error, encode_success};
use super::validate_layout_tree;

impl App {
    /// Rearranges the target tab when the request names live panes; `None`
    /// hands the request to upstream's rebuild path.
    pub(super) fn apply_layout_in_place(
        &mut self,
        id: &str,
        params: &LayoutApplyParams,
    ) -> Option<String> {
        let tab_id = params.tab_id.as_deref()?;
        let workspace_id = params.workspace_id.as_deref();
        names_live_panes(&params.root)
            .then(|| self.rearrange_tab(id.to_owned(), tab_id, workspace_id, &params.root))
    }

    fn rearrange_tab(
        &mut self,
        id: String,
        tab_id: &str,
        workspace_id: Option<&str>,
        root: &LayoutNode,
    ) -> String {
        let Some((ws_idx, tab_idx)) = self.parse_tab_id(tab_id) else {
            return encode_error(id, "tab_not_found", format!("tab {tab_id} not found"));
        };
        if workspace_id.is_some_and(|ws| self.parse_workspace_id(ws) != Some(ws_idx)) {
            return encode_error(
                id,
                "invalid_target",
                format!("tab {tab_id} is not in that workspace"),
            );
        }
        if let Err(message) = validate_layout_tree(root) {
            return encode_error(id, "invalid_layout", message);
        }
        let current: HashSet<PaneId> = self.state.workspaces[ws_idx].tabs[tab_idx]
            .layout
            .pane_ids()
            .into_iter()
            .collect();
        let mut leaves = Vec::new();
        let tree = match self.live_tree(ws_idx, &current, root, &mut leaves) {
            Ok(tree) => tree,
            Err(message) => return encode_error(id, "invalid_layout", message),
        };
        if leaves.len() != current.len() {
            return encode_error(
                id,
                "invalid_layout",
                format!(
                    "layout names {} of the tab's {} panes; name each exactly once",
                    leaves.len(),
                    current.len()
                ),
            );
        }

        let tab = &mut self.state.workspaces[ws_idx].tabs[tab_idx];
        tab.layout = TileLayout::from_saved(tree, tab.layout.focused());
        for (pane_id, pane) in leaves {
            self.apply_layout_pane_label(ws_idx, pane_id, pane);
        }

        self.schedule_session_save();
        self.emit_layout_updated_event(ws_idx, tab_idx);
        let Some(layout) = self.layout_description(ws_idx, tab_idx) else {
            return encode_error(id, "layout_apply_failed", "layout unavailable");
        };
        encode_success(id, ResponseResult::LayoutApply { layout })
    }

    /// Converts the request tree to a layout tree over the tab's own panes,
    /// collecting each leaf; rejects unknown, foreign and repeated panes.
    fn live_tree<'a>(
        &self,
        ws_idx: usize,
        current: &HashSet<PaneId>,
        node: &'a LayoutNode,
        leaves: &mut Vec<(PaneId, &'a LayoutPane)>,
    ) -> Result<Node, String> {
        match node {
            LayoutNode::Pane { pane } => {
                let Some(raw) = pane.pane_id.as_deref() else {
                    return Err("every leaf needs a pane_id to rearrange a tab in place".into());
                };
                let pane_id = match self.parse_pane_id(raw) {
                    Some((pane_ws, pane_id)) if pane_ws == ws_idx && current.contains(&pane_id) => {
                        pane_id
                    }
                    _ => return Err(format!("pane {raw} is not in this tab")),
                };
                if leaves.iter().any(|(seen, _)| *seen == pane_id) {
                    return Err(format!("pane {raw} appears more than once"));
                }
                leaves.push((pane_id, pane));
                Ok(Node::Pane(pane_id))
            }
            LayoutNode::Split {
                direction,
                ratio,
                first,
                second,
            } => Ok(Node::Split {
                direction: match direction {
                    SplitDirection::Right => Direction::Horizontal,
                    SplitDirection::Down => Direction::Vertical,
                },
                ratio: valid_split_ratio(*ratio),
                first: Box::new(self.live_tree(ws_idx, current, first, leaves)?),
                second: Box::new(self.live_tree(ws_idx, current, second, leaves)?),
            }),
        }
    }
}

fn names_live_panes(node: &LayoutNode) -> bool {
    match node {
        LayoutNode::Pane { pane } => pane.pane_id.is_some(),
        LayoutNode::Split { first, second, .. } => {
            names_live_panes(first) || names_live_panes(second)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::test_support::exiting_test_command;
    use super::*;
    use crate::api::schema::{ErrorResponse, EventData, SuccessResponse};
    use crate::config::{Config, ShellModeConfig};
    use crate::workspace::Workspace;

    /// A tab of three side-by-side panes; returns them in tree order.
    fn app_with_three_columns() -> (App, Vec<PaneId>) {
        let (_api_tx, api_rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(
            &Config::default(),
            crate::app::AppPolicy::TEST,
            None,
            api_rx,
            crate::api::EventHub::default(),
        );
        app.state.default_shell = exiting_test_command().into();
        app.state.shell_mode = ShellModeConfig::NonLogin;
        app.state.workspaces = vec![Workspace::test_new("in-place")];
        app.state.active = Some(0);
        app.state.selected = 0;
        app.state.workspaces[0].test_split(Direction::Horizontal);
        app.state.workspaces[0].test_split(Direction::Horizontal);
        app.state.ensure_test_terminals();
        let panes = app.state.workspaces[0].tabs[0].layout.pane_ids();
        (app, panes)
    }

    fn leaf(app: &App, pane_id: PaneId) -> LayoutNode {
        LayoutNode::Pane {
            pane: LayoutPane {
                pane_id: app.public_pane_id(0, pane_id),
                ..LayoutPane::default()
            },
        }
    }

    fn split(direction: SplitDirection, first: LayoutNode, second: LayoutNode) -> LayoutNode {
        LayoutNode::Split {
            direction,
            ratio: 0.5,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    fn apply(app: &mut App, root: LayoutNode) -> String {
        let params = LayoutApplyParams {
            workspace_id: Some(app.public_workspace_id(0)),
            tab_id: app.public_tab_id(0, 0),
            tab_label: None,
            focus: false,
            root,
        };
        app.handle_layout_apply("req".into(), params)
    }

    fn error_code(response: &str) -> String {
        serde_json::from_str::<ErrorResponse>(response)
            .unwrap()
            .error
            .code
    }

    #[test]
    fn rearranges_live_panes_without_replacing_the_tab() {
        let (mut app, panes) = app_with_three_columns();
        let terminals_before = app.state.terminals.len();
        let focused = app.state.workspaces[0].tabs[0].layout.focused();
        // Columns become one pane on top, two side by side below.
        let root = split(
            SplitDirection::Down,
            leaf(&app, panes[2]),
            split(
                SplitDirection::Right,
                leaf(&app, panes[0]),
                leaf(&app, panes[1]),
            ),
        );

        let response = apply(&mut app, root);

        let success: SuccessResponse = serde_json::from_str(&response).unwrap();
        let ResponseResult::LayoutApply { layout } = success.result else {
            panic!("expected layout apply response");
        };
        assert_eq!(layout.tab_id, app.public_tab_id(0, 0).unwrap());
        assert_eq!(app.state.workspaces[0].tabs.len(), 1);
        assert_eq!(app.state.terminals.len(), terminals_before);
        let tab_layout = &app.state.workspaces[0].tabs[0].layout;
        assert_eq!(tab_layout.pane_ids(), vec![panes[2], panes[0], panes[1]]);
        assert_eq!(tab_layout.focused(), focused);
        assert!(matches!(
            tab_layout.root(),
            Node::Split {
                direction: Direction::Vertical,
                ..
            }
        ));
        assert!(matches!(
            &app.event_hub
                .events_after(0)
                .last()
                .expect("layout event")
                .1
                .data,
            EventData::LayoutUpdated { .. }
        ));
    }

    #[test]
    fn rejects_a_workspace_that_does_not_own_the_tab() {
        let (mut app, panes) = app_with_three_columns();
        app.state.workspaces.push(Workspace::test_new("other"));
        let root = split(
            SplitDirection::Down,
            leaf(&app, panes[0]),
            split(
                SplitDirection::Down,
                leaf(&app, panes[1]),
                leaf(&app, panes[2]),
            ),
        );
        let params = LayoutApplyParams {
            workspace_id: Some(app.public_workspace_id(1)),
            tab_id: app.public_tab_id(0, 0),
            tab_label: None,
            focus: false,
            root,
        };

        let response = app.handle_layout_apply("req".into(), params);

        assert_eq!(error_code(&response), "invalid_target");
        assert_eq!(app.state.workspaces[0].tabs[0].layout.pane_ids(), panes);
    }

    #[test]
    fn rejects_a_layout_that_drops_a_pane() {
        let (mut app, panes) = app_with_three_columns();
        let root = split(
            SplitDirection::Right,
            leaf(&app, panes[0]),
            leaf(&app, panes[1]),
        );

        assert_eq!(error_code(&apply(&mut app, root)), "invalid_layout");
        assert_eq!(app.state.workspaces[0].tabs[0].layout.pane_ids(), panes);
    }

    #[test]
    fn rejects_a_repeated_pane() {
        let (mut app, panes) = app_with_three_columns();
        let root = split(
            SplitDirection::Right,
            leaf(&app, panes[0]),
            split(
                SplitDirection::Down,
                leaf(&app, panes[1]),
                leaf(&app, panes[1]),
            ),
        );

        assert_eq!(error_code(&apply(&mut app, root)), "invalid_layout");
    }

    #[test]
    fn rejects_a_leaf_without_a_pane_id_instead_of_spawning() {
        let (mut app, panes) = app_with_three_columns();
        let root = split(
            SplitDirection::Right,
            leaf(&app, panes[0]),
            split(
                SplitDirection::Down,
                leaf(&app, panes[1]),
                LayoutNode::Pane {
                    pane: LayoutPane::default(),
                },
            ),
        );

        assert_eq!(error_code(&apply(&mut app, root)), "invalid_layout");
        assert_eq!(app.state.workspaces[0].tabs.len(), 1);
    }
}
