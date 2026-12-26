# Standalone desktop system integration

The binary owns `mod system`. Install it once on the main window after Kit
initialization and registration of the host's close and quit actions. Use
`system::window_options(defaults, cx)` before opening the window. Only after
`gpui_kit::open_window` resolves successfully can the host call
`system::install(window, view, backend, handle, cx)` with the returned handle
and workspace. The adapter retains a weak workspace handle. It never starts
another runtime or backend.

The optional `system::acquire()?` returns an advisory file lock held by an
`Instance` or `None` on contention. If enabled by the host, obtain it before
opening the backend and hold it through shutdown. The empty `desktop.lock`
file stays in the configuration directory. The OS releases the lock on process
exit. This does not activate the first process. The standalone binary only enables the experiment with
`QIANLIER_EXPERIMENTAL_SINGLE_INSTANCE=1`. No global hotkey is registered.

## Workspace

The main window opens at 1220×790 logical points with a content minimum
of 880×540. The title bar and status bar fit inside this minimum. At
45 rem wide or less, Proxy keeps the navigation rail and switches between
the list and the selected detail. The detail includes a back button. Wide editors scroll inside their
own viewport. The standalone host calls `Workspace::restore_appearance` once
after mounting. See the [persistence policy](persistence-policy.md).

The title bar uses one fixed-size play or stop button with a localized
accessible name and shortcut hint. The same 32 px target keeps a 24 px slot
and a centered 20 px icon box. The neutral stop square and play symbol crossfade in place
and respect reduced motion. Pending commands retain the requested action
and disable repeat dispatch until queued service changes drain. The adjacent
32 px system proxy button uses a monitor and network symbol. Only verified
management of the current listener earns the blue check. A clock indicates
pending work and a warning identifies conflicts or a failed recovery.
Keyboard focus and hover explain the current action or its prerequisite.

The Proxy sessions toolbar queries its pane during layout. At 640 logical
pixels and above, search sits between the view selector and session actions.
Below that width, search fills the next row. The count reflects matching
sessions before tree grouping and the display limit. Narrow panes may omit
the label or wrap long ratios. Dragging preserves the search entity, drafts
and list scroll handle. The detail arrow opens the single-pane detail or
focuses the current request actions in split view.

The footer shows the loopback client endpoint on the left
and the shared network service picker on the right. Open the endpoint for
the listener pair and pending configuration. Saving ports leaves the running
address unchanged until restart. See [system proxy](settings-capabilities.md#macos-system-proxy).

A listener change invalidates pending diagnostics, even when the new port
matches the old one. Only the current HTTP endpoint's own failed probe
indicates an unreachable listener. Recovery checks and conflicts stay
independent. Start, stop and listener failures keep a localized footer
button across navigation, refresh and retries. Click or use Enter or Space
to inspect the cause and recovery actions. Escape returns focus to the
button. A successful retry or a verified recovery clears the corresponding
failure. Only a bind or listen error with `AddrInUse` reports an occupied port.

Proxy reports dropped records in the footer alongside the listener.
Loss counts survive navigation and stopping. Starting or changing mode
resets them. Receivers read the current total on subscription and after lag.

## Commands

The File, Capture, View and Help menus use the same GPUI actions as the
application shortcuts. The modifier is Command on macOS and Control on
other desktop platforms. The ten keys L, S, Return, period, 1, 2, F, T, K
and R clear sessions, export HAR, start, stop, navigate to Proxy, navigate to
Capture, focus search, toggle tree/list, clear search and replay respectively.

Bind shortcuts before installing the menu bar. On macOS, after each rebuild
the host replaces a literal `enter` on the localized Capture → Start item
with AppKit's Return character (`\r`). The GPUI binding, modifier mask and
action stay unchanged. File, Capture and View keep their workspace-defined
enabled states during AppKit validation. Edit retains native validation
for the focused input. While a focused Kit text field, text area or editor
has marked text, the host ignores Start from the application menu or keyboard.
The next Start after composition ends works normally. An explicit tray click
still follows the service state.

The filter editor and clear confirmation own input in their window.
Suppress workspace commands from application menus, shortcuts and the
tray while either is open. The editor handles Command-S for save and
Command-Return for temporary application locally, respecting marked text.
Escape discards the edit or cancels clearing. Initial focus in the clear
confirmation is Cancel. Return focus to the invoking control when possible.

In Proxy, Shift plus the application modifier and F dispatches `FindBody`.
It searches the current Request or Response body and opens Response from
other detail tabs. Escape in the search input returns focus to the find button.
The host binds CloseInspector and QuitInspector.
HAR dialogs, file contents, traffic copies and command validation
belong to the workspace. Canceled or failed exports cannot grant a new
reveal target. Only a successful HarExported event enables the explicit
reveal action. Its path is kept in memory and checked again at use. The only
directory opener uses the backend's existing logs directory.

On macOS, left-click the tray icon to show the main window. Right-click for
visibility, start, stop, settings and quit. With other windows open, hiding
minimizes only the main window. Start and stop use separate workspace commands
and share the toolbar's eligibility check with the application menu and
shortcuts. On Capture, Start requires a loaded, available selection. Stop
remains available for a running service even without a selected device.
A start or stop blocks both commands across routes until the command returns
and the workspace processes its queued service events. The status receiver
takes priority over the completion signal. A failed or redundant request
without a status change releases the controls using the current state.
The host rebuilds menus only when the locale, route, command availability
or export availability changes. It checks eligibility again before dispatch. The tray
uses the existing Qianlier template image and the platform's tint. Its
process-wide event callbacks forward only known menu IDs or the registered
icon's left mouse release. Only the standalone binary should install them.

## Privacy and lifetime

A background breakpoint sends a fixed localized alert with no traffic data,
URL, ID or backend error. Pending alerts coalesce. The macOS adapter checks
for a bundle identifier before accessing the notification center, requests
alert permission under the app's own identity, and reports refusal or failure
in the window. System acceptance does not guarantee presentation. Closing the
main window cancels the callback receiver. No system notification is required
to review the breakpoint inside the app.

The main window tracks its last windowed frame in memory. At main close or
app quit the first callback writes `desktop-window.json` in the backend
configuration directory through a same-directory temporary file. It skips a
write when it detects changes since loading. The snapshot stores display UUID,
origin, content size and measured title bar height in logical pixels. Restore
uses the matching display or the primary display, clamped to the visible work
area. A missing or malformed snapshot uses the centered default fitted to that area.
Closing an auxiliary window does not flush the main frame or shut down
services. Tray quit only requests GPUI quit. The host owns last-window
handling and the single backend shutdown shared with its fallback.

The main-window close callback and app quit consume the same pending frame
at most once. If the saved display UUID is missing, the host fits the content
on the primary work area with room for the title bar. A display that cannot
accommodate the minimum gives way to another available display that can.
When none can, keep the minimum and pin the origin to the work area on
each undersized axis. Resizing and leaving fullscreen use the same minimum.

The quit observer and event-loop fallback share one synchronous shutdown.
On native targets, GPUI 0.3.0 invokes each quit observer synchronously,
clears windows and flushes effects, then waits up to 200 ms for the returned
futures together. The host observer blocks on Tokio before returning its
ready future because AppKit can terminate without returning from the event
loop. Backend shutdown waits for the service lock, system proxy manager
and any required restoration before disconnecting. Delayed restoration
or OS commands can therefore delay quit beyond 200 ms. This protects the
restoration attempt but does not guarantee a bounded exit time or success.
