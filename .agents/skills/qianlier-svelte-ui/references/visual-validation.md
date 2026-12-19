# Visual Validation

Verify at minimum:

- Desktop: `1280x720` or the configured default Tauri window.
- Narrow supported window: confirm toolbar, session list, tabs, and detail inspector remain contained.
- Long CONNECT/URL row, empty session list, large headers, JSON/text body, binary body, and image preview.
- Drag splitters at both limits and verify neither panel overlays its neighbor.
- Keyboard focus, disabled controls, loading state, and error feedback.

Run:

```bash
pnpm check
pnpm build:web
pnpm check:layout
```

Use the in-app browser for screenshots and DOM measurements. `design-preview.html` supplies visual intent; current runtime data and interaction contracts take precedence.
