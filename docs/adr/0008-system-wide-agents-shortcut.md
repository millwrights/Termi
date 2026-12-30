# 0008. System-wide shortcut for agent sessions

Status: accepted
Date: 2026-12-30
Deciders: fork owner for the need; Claude for the approach
Partly supersedes: [ADR 0006](0006-remove-music-add-companion-shortcuts.md), only rejecting global hotkeys

## Context

With several monitors, Termi can be full screen on one while the owner works in another app elsewhere. ⌘J needs Termi focused. While Termi's window is covered or on another Space, eframe skips `ui`, so sessions went stale and agent notifications stopped.

## Decision

Register one rebindable system-wide shortcut, ⌃⌥⌘J, as a Carbon hot key. It toggles the agents window on the display with the pointer. ⌘J stays local, because other apps use it.

Read terminals, poll agents and publish sessions in eframe's `logic`, which also runs while hidden. Repaint every 300 ms then. Opt Termi and the companion process out of App Nap; the Mac can still sleep.

## Alternatives

### Make ⌘J system-wide

Takes ⌘J from Chrome, Finder and others.

### NSEvent global monitor

Needs Accessibility permission and cannot consume the key.

## Consequences

- Agent notifications also arrive while Termi is covered.
- A hidden Termi keeps polling agents, at a small CPU cost.
- Key codes are positional: on non-US layouts the letter follows the US position.

## Evidence

- [Hot key checks](../../src/hotkey.rs)
- [Native smoke checks](../../companion/smoke.ts)
- Live run, 2026-12-30, one display: Termi hidden, Chrome active, shortcut toggled the window; sessions stayed under 600 ms old after 25 seconds hidden. Several displays not tested.

## Linked specs

- None.
