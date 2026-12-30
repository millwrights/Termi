# 0006. Remove music from the companion and drive it by shortcut

Status: accepted
Date: 2026-12-30
Deciders: fork owner for scope; Claude for implementation
Partly superseded-by: [ADR 0007](0007-open-agents-window-without-companion.md), only ⌘J depending on the companion; [ADR 0008](0008-system-wide-agents-shortcut.md), only rejecting global hotkeys
Partly supersedes: [ADR 0003](0003-glass-session-panel.md), only "Keep [...] the existing music [...] controls"

## Context

The companion polled Apple Music and Spotify every 1.8 seconds, showed artwork and controls, and tinted wave glass with album colours. The fork owner does not want music. Agent sessions needed a pointer trip to the notch.

The agents window belongs to a separate process and takes key focus while open. Termi cannot see the key press that should hide it.

## Decision

Remove playback polling, artwork, controls and album colours. Wave glass keeps its built-in gradient.

Add rebindable shortcuts for agent sessions (⌘J) and keep awake (⇧⌘K). Termi writes running press counts and current bindings to `commands` in the companion directory. The companion acts on count changes, and matches the bindings itself while the agents window is focused.

Keep the Apple events entitlement and usage description. Programs run inside Termi may need them.

## Alternatives

### Global hotkeys

Work from any app, but claim key combinations system-wide. Not requested. Can be added later.

### Hide music behind a setting

Keeps polling code and Automation prompts for an unwanted feature.

## Consequences

- No player polling and no Automation prompt from Termi itself.
- Merges from upstream will conflict where upstream changes music code.
- Shortcuts work only while Termi or the agents window is focused.
- The response contract in ADR 0003 is unchanged.

## Evidence

- [Command parsing checks](../../companion/commands.test.ts)
- [Native smoke checks](../../companion/smoke.ts)

## Linked specs

- None.
