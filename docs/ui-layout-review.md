# Qianlier UI Layout Review and Optimization Plan

## 1. Review scope

This review covers the current Svelte application shell and all primary workspaces:

- Window chrome: `TitleBar`, `Toolbar`, `StatusBar`
- Proxy: session sidebar, filters, session rows, request header, content tabs
- PCAP: capture toolbar, packet table, detail and hex panes
- VPN: metric summary, tunnel cards, connections and DNS lists
- Settings: dialog, navigation, forms and rule lists
- Window constraints and narrow-window behavior

The reference is the current implementation plus `design-preview.html`. The goal is a dense desktop engineering tool, so the review favors scan efficiency, stable geometry, predictable resizing and clear hierarchy over large touch-oriented controls.

## 2. Executive findings

### P0: Layout can enter invalid states

1. The Tauri window allows `480 x 320`, but the Proxy workspace always keeps a sidebar of at least `280px`, a splitter and the detail pane. At the configured minimum width, tabs, request actions and detail content cannot remain usable.
2. The CSS breakpoint at `920px` only stacks overview and PCAP content. It does not define a narrow layout for the Proxy sidebar, request header, settings dialog, tabs or toolbar.
3. The Proxy drag logic clamps the sidebar to `200px`, while the inline style clamps it back to `280px`. The visible result and pointer behavior disagree.
4. Several shell rows have no explicit stable height. The title bar is `38px`, but the toolbar and status bar derive height from their children. This makes the app frame differ from both `design-preview.html` and the documented `38/46/flexible/28` shell grid.
5. The PCAP workspace does not grow to fill the main panel. In the empty state at `1280 x 720`, it occupies only `274px`: the table receives `54px`, the fixed detail pane receives `220px`, and the rest of the main area is unused.

### P1: Density is locally reasonable but globally inconsistent

1. Controls use at least seven nearby heights: `20, 22, 24, 26, 28, 30, 32, 36px`. Most do not represent a meaningful semantic difference.
2. Horizontal padding alternates among `6, 8, 10, 12, 14px`; section rhythm is therefore inconsistent between Proxy, PCAP, VPN and Settings.
3. The UI mixes global CSS, component CSS, Tailwind utilities and inline style. Repeated dimensions cannot be changed or verified centrally.
4. `12px` uppercase labels with heavy weight and `0.08em` tracking are visually louder than the `12px` body text, even though they should be secondary hierarchy.

### P1: Primary workflows spend space on duplicate or low-value controls

1. The toolbar has both a stateful Start/Running button and a persistent Pause button. Pause remains visible when idle and duplicates Stop semantics without a distinct state model.
2. Proxy uses four stacked sidebar rows before records begin: header, search, filters and view switch. This consumes about `132px` before any traffic is shown.
3. The request header combines method, long URL, status, TLS, duration and two text buttons in one non-wrapping row. It is fragile below normal desktop widths.
4. Eight equal-priority detail tabs overflow early. Less frequent tabs such as SSL, Timing and Notes compete with Request and Response.

### Measured baseline

Measurements were taken from the running Vite application with the current mock traffic data:

| Viewport | Element | Current measurement | Consequence |
|---|---|---:|---|
| `1280 x 720` | Toolbar | `31px` high | Visually compressed relative to the title bar and 28px controls |
| `1280 x 720` | Status bar | `19px` high | Text nearly fills the row; weak separation from content |
| `1280 x 720` | Request header | `47px` high | Costs more vertical space than the main toolbar |
| `1280 x 720` | Sidebar fixed chrome | `158px` through view switch | Records start too low in a dense inspector |
| `720 x 640` | Detail tabs | `425px` visible / `562px` required | Horizontal tab scrolling begins |
| `480 x 640` | Proxy detail | `185px` wide | URL and overview values wrap one character per line |
| `480 x 640` | Workspace | `480px` visible / `588px` required | Internal horizontal overflow and clipped detail content |
| `480 x 640` | Toolbar | `480px` visible / `488px` required | Primary shell controls exceed the supported window width |
| `1280 x 720` | PCAP workspace | `274px` high | Does not fill the available main area |

## 3. Target layout system

### 3.1 Base grid and spacing tokens

Use a 4px base grid. Permit 2px only for optical adjustments and dense table separators.

| Token | Value | Intended use |
|---|---:|---|
| `--space-1` | `4px` | icon/text micro gap, compact row gap |
| `--space-2` | `8px` | control gap, dense cell padding |
| `--space-3` | `12px` | toolbar edge, panel inset |
| `--space-4` | `16px` | normal content inset |
| `--space-5` | `20px` | dialog section separation |
| `--space-6` | `24px` | major section separation |

Rules:

- Do not introduce arbitrary `6px`, `7px`, `9px`, `10px` or `14px` spacing unless documented as an optical exception.
- Panel edge padding is `12px` in dense workspaces and `16px` in Settings.
- Neighboring controls use `8px`; controls that form one compound control use `4px`.
- Repeated rows use vertical padding from one density token, not one-off values.

### 3.2 Component dimensions

| Element | Target | Notes |
|---|---:|---|
| Title bar | `38px` | Matches macOS overlay and current traffic-light position |
| Main toolbar | `40px` | Explicit height; enough room for 28px controls |
| Status bar | `24px` | Explicit height; 11px text |
| Default control | `28px` | buttons, fields, segmented controls |
| Compact control | `24px` | table actions, chips, badges with interaction |
| Icon button | `28 x 28px` | icon 14px; consistent hit area |
| Detail tab | `32px` | reduce current 36px vertical cost |
| Session row | `52px` list / `44px` tree | stable, content-independent height |
| Table row | `28px` | PCAP and key/value tables |
| Splitter hit area | `8px` | visual rule may remain 1px or 2px |

Avoid `22px` interactive buttons. They are difficult to target and visually collide with 20px status pills. A compact button should still be 24px high.

### 3.3 Typography

| Role | Size / line-height | Weight |
|---|---|---:|
| Body | `12px / 18px` | 400 |
| Dense metadata | `11px / 16px` | 400 |
| Monospace payload | `11px / 17px` | 400 |
| Section label | `11px / 16px` | 650 |
| Panel title | `13px / 20px` | 650 |
| Metric value | `24px / 28px` | 700 |

Section labels should use normal letter spacing. Uppercase is acceptable for very short protocol/table labels, but not as the default heading treatment.

## 4. Component-by-component optimization

### 4.1 Application shell

**TitleBar**

- Keep `38px`, but use `28 x 28px` icon buttons with actual icon components and tooltips.
- Keep the left `80px` traffic-light safe area on macOS. Reserve a centered app/window title only if it remains draggable and does not compete with actions.
- Use a `4px` action gap instead of the current `6px`.

**Toolbar**

- Set `height: 40px; flex: 0 0 40px; padding-inline: 12px`.
- Keep the mode selector at `28px`; reduce each segment from a fixed `56px` minimum to `52px`, while preserving text fit.
- Replace the separate endpoint pill with compact inline status: state dot, endpoint, optional copy action. Give it `max-width` and ellipsis behavior.
- Replace Start + Pause with one state-aware primary control: Start, Starting, Stop, Stopping, Retry. This saves width and reflects the actual service state machine.
- At widths below `760px`, retain modes and the primary action; move endpoint and secondary actions into an overflow menu.

**StatusBar**

- Set an explicit `24px` height and `11px` type.
- Replace literal `|` separators with CSS borders or muted divider elements.
- Keep service state and request count on the left; move transfer totals and dropped count to the right.
- Hide transfer totals first under narrow widths, never the current state or dropped warning.

### 4.2 Proxy workspace

**Workspace split**

- Default sidebar width: `320px`; allowed range: `240-480px` on normal windows.
- Make the drag constraint and CSS constraint share one source of truth.
- Increase the splitter hit target to `8px` without increasing its visual weight.
- Persist sidebar width per user and clamp it against current window width.
- Below `720px`, switch to a single-pane drill-in flow: session list or detail, with a Back button in detail. Do not squeeze both panes into 480px.

**Sidebar header, search, filters and view mode**

- Use a compact `24px` sidebar header matching the former Resource/Status table-heading treatment.
- Merge the record count and clear action into the sidebar header; do not reserve a second row for Resource/Status labels.
- Replace the `x Clear` text treatment with a trash icon button and tooltip; enable only when records exist.
- Keep the Filter Host search field at `28px` with `8px` outer padding, docked below the scrolling session list.
- Keep status filters and List/Tree selection above the session list. Use horizontal scrolling for status families when space is constrained.
- Show HTTPS as a lock icon plus text in the filter menu, not an emoji inside a chip.
- Keep pre-list chrome to `60px` for the compact heading and filter toolbar; the `36px` Filter Host field is docked below the list.

**Session rows**

- Use fixed tracks `44px minmax(0, 1fr) 56px`; the current `78px` metadata track is wider than its content needs.
- Keep method at `40 x 20px`; align it to the top content line, not the vertical center of all metadata.
- Use one primary line for host/path context and one secondary line for protocol, size and duration. Avoid three compressed lines at 48px height.
- Use tabular numerals for status, duration and byte size.
- Tree rows can hide the host and use `44px`; list rows should use `52px`.
- Selected state needs both the 2px accent edge and stronger text contrast; background alone is too subtle in the light theme.

**Request header**

- Make this a `40px` toolbar with three zones: request identity, response summary, actions.
- Keep method fixed, URL flexible with ellipsis, status/duration fixed.
- Convert Copy cURL and Replay to icon buttons with tooltips. Keep text labels available in an overflow menu and accessibility names.
- Do not append `OK` to every status code; use the actual reason phrase when available or show the numeric code alone.
- At narrow width, hide TLS and duration into a request metadata popover before truncating the URL further.

**Detail tabs and content**

- Reduce tab height from `36px` to `32px` and horizontal padding from `12px` to `10px`.
- Keep Overview, Request and Response permanently visible. Move SSL, Timing and Notes into a More menu when space is insufficient.
- Use one content inset: `12px` for dense tables/code, `16px` for overview cards.
- Avoid cards around every subsection. Overview can use unframed two-column sections separated by borders; reserve cards for independently actionable blocks.
- Replace viewport-derived table heights such as `calc(100vh - 220px)` with parent `min-height: 0` and container scrolling.

### 4.3 PCAP workspace

- Make `.pcap-workspace` fill the remaining panel height with `flex: 1; min-height: 0`; the packet table receives remaining space before any split refinements.
- The capture toolbar must wrap or adapt; today device selector, BPF field, count and button compete in one row.
- At `>= 900px`, use columns: label, device `220px`, filter `minmax(200px, 1fr)`, count, action.
- Below `900px`, hide the eyebrow and place device/filter on the first row, count/action on a compact second row.
- Set packet header to `28px` and body rows to `28px`; use consistent `8px` horizontal cell padding.
- Replace the fixed `220px` detail pane height with a resizable split, defaulting to 35% and clamped to `160-420px`.
- Replace the fixed `380px` hex pane with `minmax(320px, 42%)`; stack it only below `760px`.
- Give the packet table explicit column widths for number, time, protocol and length. Source, destination and info absorb remaining space.
- Empty state should include a concise action-linked message, vertically centered within the table region rather than padded by one table row.

### 4.4 VPN workspace

- Reduce metric value from `28px` to `24px`; keep metric cards at a stable minimum height of `76px`.
- Use `repeat(auto-fit, minmax(160px, 1fr))` instead of collapsing all four metrics to one column at `920px`. Two columns are appropriate for medium widths.
- Keep section inset at `12px`; current section labels and grids align well and should share the same token.
- Tunnel cards should use a two-row header/meta structure with a maximum of three metadata columns before wrapping.
- Replace emoji status/warning marks with the shared icon set to avoid inconsistent glyph metrics.
- Connection rows need responsive grid templates: hide or fold tunnel detail below `900px`, and switch to a stacked key/value row below `680px`.

### 4.5 Settings dialog

- Increase width from `760px` to `min(820px, calc(100vw - 32px))`; retain a maximum height based on viewport.
- Use `44px` title bar, `184px` navigation and `16px` panel padding.
- Standardize settings rows to a `160px minmax(0, 1fr)` grid with `12px` gaps and `12px` vertical padding.
- Form fields should be `28px` high and no wider than needed: ports `96px`, numeric values `120px`, paths and URLs flexible.
- At widths below `640px`, turn the left navigation into a top select/menu and use one content column.
- Rule rows need explicit Pattern, Phase/Target and Actions columns. Current inline flex plus per-element max widths produces unpredictable truncation.
- Empty states should occupy one standard `40px` row. Add Rule remains directly below the list, aligned to the leading edge.

## 5. Responsive contract

The current app declares a `480px` minimum window, so responsive behavior must be intentional rather than partial.

| Width | Contract |
|---:|---|
| `>= 1200px` | Full two-pane Proxy, all request tabs, one-row toolbars |
| `900-1199px` | Two-pane Proxy with 280px sidebar, adaptive PCAP/VPN grids |
| `720-899px` | Two-pane Proxy with 240px sidebar, secondary toolbar data collapses |
| `480-719px` | Single-pane Proxy drill-in, compact toolbar, Settings single navigation control |

Alternative: if a single-pane layout is not desired, raise Tauri `minWidth` to at least `900px`. Keeping `480px` while retaining a permanently split workspace is not a valid design contract.

## 6. Code and styling constraints

1. Define spacing, dimensions, type and z-index tokens once in `app.css`.
2. Use global utility/component classes only for primitives such as button, icon button, field, tabs and splitters.
3. Use component-scoped CSS for component layout. Avoid new inline style except values that are truly runtime-derived, such as splitter position or timing-bar width.
4. Do not mix Tailwind arbitrary values and global component classes on the same element for the same property.
5. Every interactive icon receives an accessible name and tooltip.
6. Every flex/grid child containing dynamic text receives `min-width: 0` and a deliberate wrap/ellipsis policy.
7. Fixed-format surfaces must have stable rows/tracks so loading, status and long labels do not move surrounding layout.
8. Use CSS container queries for sidebar/detail internals where behavior depends on panel width rather than full window width.

## 7. Executable task list

### UI-01: Establish layout tokens and primitives - P0

**Changes**

- Add spacing, control-height, shell-height and typography tokens.
- Normalize `.btn`, `.btn-sm`, `.icon-button`, `.field`, `.segmented`, `.tab` and `.pill`.
- Remove duplicate dimension declarations as components migrate.

**Verify**

- Search finds no interactive height outside the approved `24/28/32px` scale, excluding shell and data visualization.
- `pnpm check` and `pnpm build` pass.
- Visual snapshots show no text clipping at 100% and 125% scale.

### UI-02: Stabilize shell geometry - P0

**Changes**

- Apply explicit `38/40/flexible/24px` shell rows.
- Consolidate service controls into one stateful primary action.
- Define toolbar and status-bar narrow priorities.

**Verify**

- At `1536x864`, `1024x768`, `720x640` and `480x640`, main content receives the exact remaining height.
- Starting/Running/Stopping/Failed labels do not resize the toolbar.
- No horizontal scrollbar appears on the app shell.

### UI-03: Correct Proxy splitter and narrow layout - P0

**Changes**

- Share sidebar bounds between CSS and drag logic.
- Add 8px splitter target and persisted width.
- Implement single-pane drill-in under `720px`, or raise application minimum width to `900px`.

**Verify**

- Dragging stops exactly at documented bounds.
- Sidebar cannot leave detail narrower than its minimum usable width.
- Selection opens detail and Back returns to the same scroll position in single-pane mode.

### UI-04: Compress Proxy navigation chrome - P1

**Changes**

- Normalize header/search/filter/view rows.
- Merge filters and view mode adaptively.
- Replace textual destructive/icon actions with shared icon buttons.

**Verify**

- Records start no lower than `104px` beneath the workspace top.
- All filters remain keyboard accessible at sidebar widths `240, 280, 320, 480px`.
- Empty, 1-record and 1,000-record states have stable geometry.

### UI-05: Normalize session rows and request header - P1

**Changes**

- Implement stable list/tree row dimensions and metadata tracks.
- Refactor request header into identity, summary and actions zones.
- Add overflow behavior for long hosts, paths and action sets.

**Verify**

- Test a 120-character hostname, 500-character path, missing status and 5-digit duration.
- Row height never changes across HTTP methods or GraphQL badges.
- Selected, hover, diff-selected and focus-visible states are distinguishable in both themes.

### UI-06: Rationalize detail tabs and content spacing - P1

**Changes**

- Apply 32px tabs and priority overflow.
- Standardize content insets and parent-based scrolling.
- Reduce unnecessary nested cards in Overview.

**Verify**

- Request, Response and Overview remain directly reachable at all supported widths.
- Each tab has exactly one intended scroll container.
- JSON, binary fallback, long headers and empty bodies do not overflow the content width.

### UI-07: Make PCAP splits and columns adaptive - P1

**Changes**

- Make the PCAP workspace fill its parent and assign remaining height to the packet table.
- Add adaptive toolbar tracks and explicit table columns.
- Make vertical and horizontal detail splits resizable.
- Add compact and stacked layouts at documented widths.

**Verify**

- In empty and populated states, the workspace bottom aligns with the top of the status bar and contains no unused strip.
- Device names and BPF expressions do not displace Capture.
- Table header and body columns remain aligned while scrolling.
- Detail and hex panes remain usable at `900px`, `720px` and `480px` widths.

### UI-08: Refine VPN information density - P2

**Changes**

- Adopt auto-fit metric grid and responsive connection rows.
- Normalize card/section spacing and icons.

**Verify**

- Metric cards render 4/2/1 columns according to available width.
- Long endpoints and DNS names wrap or truncate without changing adjacent columns.

### UI-09: Refactor Settings layout - P1

**Changes**

- Normalize dialog, navigation, rows and fields.
- Add single-column narrow mode.
- Replace rule-list inline styles with explicit columns.

**Verify**

- Every section works at `820x620`, `640x560` and `480x480`.
- Dialog title/actions remain visible while panel content scrolls.
- Long paths and rule targets do not create horizontal page scrolling.

### UI-10: Add visual layout regression checks - P0

**Changes**

- Add deterministic mocked traffic fixtures for UI preview/testing.
- Capture dark/light snapshots for Proxy list/tree/detail, PCAP, VPN and Settings.
- Add DOM assertions for shell heights, overflow and panel bounds.

**Verify**

- Snapshot matrix covers `1536x864`, `1024x768`, `720x640` and `480x640` where supported.
- Automated checks fail on overlapping elements, body-level horizontal overflow and clipped primary actions.
- `pnpm check`, `pnpm build` and the visual suite pass in CI.

## 8. Recommended execution order

1. `UI-01` and `UI-02`: create the shared geometry contract.
2. `UI-03` and `UI-10`: eliminate invalid window states and establish regression protection.
3. `UI-04`, `UI-05`, `UI-06`: complete the primary Proxy workflow.
4. `UI-07` and `UI-09`: fix the most fragile secondary layouts.
5. `UI-08`: refine VPN after shared primitives are stable.

Each task should be one independently reviewable commit. Do not combine visual token migration with unrelated state or backend changes.
