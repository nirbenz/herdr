use super::*;
use crate::api::schema::Method;

fn agent(pane_id: &str, agent_status: AgentStatus, state_change_seq: u64) -> ClientShellAgent {
    ClientShellAgent {
        pane_id: pane_id.into(),
        workspace_id: "ws_2".into(),
        tab_id: "tab_2".into(),
        name: None,
        display_agent: Some("codex".into()),
        agent: Some("codex".into()),
        title: None,
        terminal_title: None,
        terminal_title_stripped: None,
        agent_status,
        state_change_seq,
        state_labels: Vec::new(),
        tokens: Vec::new(),
        focused: false,
    }
}

fn jump_state_with(agents: Vec<ClientShellAgent>) -> ClientShellState {
    let mut config = ClientShellConfig::from_config(&Config::default());
    config.toast_delivery = crate::config::ToastDelivery::Herdr;
    config.toast_delay_seconds = 0;
    let mut state = ClientShellState::new(config);
    let mut projected = snapshot();
    projected.agents = agents;
    state.set_snapshot(Box::new(projected));
    state
}

/// Agents that do not wait on you, so only popups drive the key.
fn jump_state() -> ClientShellState {
    jump_state_with(vec![
        agent("pane_2", AgentStatus::Working, 1),
        agent("pane_3", AgentStatus::Working, 2),
    ])
}

fn notify(state: &mut ClientShellState, pane_id: &str) {
    state.receive_notification(
        &ClientEndpointId::Local,
        SemanticNotification {
            kind: SemanticNotificationKind::NeedsAttention,
            title: "codex needs attention".into(),
            body: None,
            sound: None,
            agent: Some("codex".into()),
            workspace_id: Some("ws_2".into()),
            tab_id: Some("tab_2".into()),
            pane_id: Some(pane_id.into()),
            position: None,
        },
        std::time::Instant::now(),
    );
    assert!(state.visible_notification.is_some());
}

fn focus(state: &mut ClientShellState, pane_id: &str) {
    let mut projected = state.snapshot.as_deref().unwrap().clone();
    projected.revision += 1;
    projected.focused_pane_id = Some(pane_id.into());
    state.set_snapshot(Box::new(projected));
}

/// The pane the key focused, or None when it did nothing.
fn press(state: &mut ClientShellState) -> Option<String> {
    let mut outcome = ClientShellInput::default();
    state.record_binding(
        crate::input::KeybindMatch::Action(crate::input::KeybindAction::OpenNotificationTarget),
        &mut outcome,
    );
    outcome.actions.iter().find_map(|action| match action {
        ClientShellAction::Endpoint { request, .. } => match &request.method {
            Method::PaneFocus(target) => Some(target.pane_id.clone()),
            _ => None,
        },
        _ => None,
    })
}

#[test]
fn second_press_returns_to_the_pane_before_the_jump() {
    let mut state = jump_state();
    notify(&mut state, "pane_2");
    assert_eq!(press(&mut state).as_deref(), Some("pane_2"));
    focus(&mut state, "pane_2");

    assert_eq!(press(&mut state).as_deref(), Some("pane_1"));
    focus(&mut state, "pane_1");
    assert_eq!(press(&mut state), None, "the way back is used once");
}

#[test]
fn moving_off_the_notification_pane_drops_the_way_back() {
    let mut state = jump_state();
    notify(&mut state, "pane_2");
    press(&mut state);
    focus(&mut state, "pane_2");
    focus(&mut state, "pane_3");

    assert_eq!(press(&mut state), None);
}

#[test]
fn chained_jumps_return_to_the_first_origin() {
    let mut state = jump_state();
    notify(&mut state, "pane_2");
    press(&mut state);
    focus(&mut state, "pane_2");
    notify(&mut state, "pane_3");
    assert_eq!(press(&mut state).as_deref(), Some("pane_3"));
    focus(&mut state, "pane_3");

    assert_eq!(press(&mut state).as_deref(), Some("pane_1"));
}

#[test]
fn without_a_popup_blocked_agents_are_walked_oldest_first_then_back() {
    let mut state = jump_state_with(vec![
        agent("pane_2", AgentStatus::Blocked, 5),
        agent("pane_3", AgentStatus::Blocked, 2),
        agent("pane_4", AgentStatus::Working, 1),
    ]);
    assert_eq!(press(&mut state).as_deref(), Some("pane_3"));
    focus(&mut state, "pane_3");
    assert_eq!(press(&mut state).as_deref(), Some("pane_2"));
    focus(&mut state, "pane_2");

    assert_eq!(press(&mut state).as_deref(), Some("pane_1"));
}

#[test]
fn popups_come_before_blocked_agents_and_are_not_visited_twice() {
    let mut state = jump_state_with(vec![
        agent("pane_2", AgentStatus::Blocked, 1),
        agent("pane_3", AgentStatus::Blocked, 2),
    ]);
    notify(&mut state, "pane_3");
    assert_eq!(press(&mut state).as_deref(), Some("pane_3"));
    focus(&mut state, "pane_3");
    assert_eq!(press(&mut state).as_deref(), Some("pane_2"));
    focus(&mut state, "pane_2");

    assert_eq!(press(&mut state).as_deref(), Some("pane_1"));
}

#[test]
fn a_blocked_agent_that_has_focus_is_not_a_target() {
    let mut state = jump_state_with(vec![agent("pane_1", AgentStatus::Blocked, 1)]);

    assert_eq!(press(&mut state), None);
}
