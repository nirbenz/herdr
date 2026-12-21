# nirbenz herdr fork

Personal build of [herdr](https://github.com/herdrdev/herdr). Upstream does not
accept unsolicited pull requests (see `CONTRIBUTING.md`), so nothing here is
meant to go upstream.

The maintained branch is `custom/herdr`: upstream `master` merged in, plus the
fork commits. `master` mirrors upstream and is never committed to.

## Sidebar tab tree

Lists tabs as tree rows under their space in the expanded sidebar, like tmux's
`choose-tree`.

```toml
[ui.sidebar.spaces]
tabs = "all" # off | active | all
```

- `off` is the default and leaves the sidebar unchanged.
- `active` lists the tabs of the focused space only.
- `all` lists the tabs of every space that has two or more tabs. A space with
  one tab gets no tab rows.

Each row shows the tab's rolled-up agent state, its number and its label. The
focused tab is bold.

Click a tab row to focus that tab, switching space (and machine) if needed.

Workspace navigation (`prefix+w`) visits tab rows too. It opens on the focused
tab, Up/Down walk spaces and tabs in sidebar order, and Enter focuses the
highlighted tab. The compact (collapsed) sidebar and the mobile layout keep
their flat space lists.

The change is client-side only; it uses the tab list and tab status the server
already sends. Most of it lives in `src/client/shell/sidebar_tabs.rs`, with
small hooks in the two sidebar renderers, mouse handling and workspace
navigation.

## Notification key goes back

`open_notification_target` (`prefix+o` by default) still jumps to the pane of
the notification popup on screen. With no popup showing, pressing it again
goes back to the pane focused before the jump, so one key visits an agent that
needs you and returns.

- The way back only holds while focus stays on the pane the key jumped to.
  Moving elsewhere drops it.
- Jumping again from that pane, to the next popup, keeps the first origin, so
  after a run of agents the key goes back to where it all started.
- A popup on screen always wins over going back.
- With no popup, the key walks blocked agents on this machine, the one blocked
  longest first, skipping panes this run already visited (popup targets
  included). Once none are left, it goes back to the origin.

Client-side only, in `src/client/shell/notification_policy.rs`
(`focus_visible_notification`), with tests in
`src/client/shell/tests/notification_jump.rs`.

## Blocked agent rows stand out

In the agents sidebar, an agent blocked on you gets a dark red row background
(a shade of the theme's red), so it is visible without reading the glyphs. The
focused row keeps `active_row_bg`.

Client-side only, in `render_agent_row` (`src/client/shell/agent_sidebar.rs`).

## Rearrange a tab in place

`layout.apply` with a `tab_id` whose leaves carry `pane_id`s rearranges that
tab's live panes into the given tree, instead of building a fresh tab of new
shells. The tab id, pane ids, processes and scrollback stay.

- The leaves must name every pane of the tab exactly once. Anything else is
  `invalid_layout`, and nothing changes or spawns.
- Only `pane_id` and `label` of a leaf are used; `cwd`, `command` and `env`
  describe the live pane and are ignored, so an exported tree applies as-is.
- Focus stays where it was. `tab_label` and `focus` are ignored.
- The request may also name the tab's `workspace_id`. Upstream rejects
  `tab_id` with `workspace_id` before touching anything, so a client that sends
  both gets an error from an upstream server, or one started before this
  build, instead of every pane restarting. dev-cockpit's `even-splits.py`
  (prefix+=) always sends both.

Server-side, in `src/app/api/layouts/in_place.rs`, with two hooks: the early
return in `handle_layout_apply` (`layouts.rs`), and `LayoutApply` in
`public_request_may_change_geometry` (`server/headless/client_views.rs`) so the
moved panes' PTYs get resized.

## Build and install

Needs the Rust toolchain from `rust-toolchain.toml` and Zig 0.16.0.

```sh
mise exec zig@0.16.0 -- cargo build --release --locked
install -m 755 target/release/herdr ~/code/bin/herdr
```

`~/code/bin` comes before Homebrew on `PATH`, so this shadows the Homebrew
`herdr`. Do not run `herdr update`; it installs the upstream release. Remove
`~/code/bin/herdr` to go back to Homebrew.

The server and client should run the same binary. After installing, restart
the server once with `herdr server stop` followed by `herdr`; the session shape
and agent sessions are restored.

## Syncing with upstream

Merge upstream `master` into the fork branch:

```sh
git fetch upstream --tags
git merge upstream/master
mise exec zig@0.16.0 cargo-nextest -- cargo nextest run --locked -E 'test(sidebar_tabs) | test(notification) | test(/layouts::/)'
mise exec zig@0.16.0 -- cargo clippy --all-targets --locked -- -D warnings
python3 scripts/config_reference_check.py
git push origin custom/herdr
```

Upstream release branches cherry-pick fixes from `master`, so a merge can
conflict in files the fork never touched. Take upstream's side there.

Conflicts, when they happen, are in the hook sites: `sidebar.rs` and
`endpoint_sidebar.rs` (row heights and the workspace render loop),
`workspace_navigation.rs` (target list), `composition.rs` (render state) and
`notification_policy.rs` (the notification key), `layouts.rs` and
`client_views.rs` (in-place layout.apply).
