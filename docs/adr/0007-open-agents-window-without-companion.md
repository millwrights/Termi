# 0007. Open the agents window without the companion

Status: accepted
Date: 2026-12-30
Deciders: fork owner for behaviour; Claude for implementation
Partly supersedes: [ADR 0006](0006-remove-music-add-companion-shortcuts.md), only ⌘J depending on the companion

## Context

⌘J expanded the companion and hung the agents window beneath it. With the companion off in settings, ⌘J opened a settings row instead. The fork owner wants the sessions directly.

## Decision

⌘J opens the agents window alone, centred on the display in use. Opened from the companion's own buttons, it still sits beneath the companion.

Both keep sharing one process. With the companion off, Termi starts that process on the first ⌘J with `--agents-only`, which never shows the companion. The companion's close button hides it and stops keep awake, but the process stays to serve ⌘J.

Keep awake still needs the companion, because its panel is the only sign that the Mac is being kept awake.

## Alternatives

### Separate process for the agents window

Cleaner split, but both read the same sessions, and two readers would compete over the single `action` file.

## Consequences

- The first ⌘J with the companion off waits for the process to start.
- With the companion off, the process stays until Termi exits or the setting changes.
- Speech stays silent while the companion is closed or off, as before.

## Evidence

- [Native smoke checks](../../companion/smoke.ts)

## Linked specs

- None.
