# 0010. Command bar for shell commands

Status: accepted
Date: 2027-01-01
Deciders: fork owner for the need and the read-only tab; Claude for the approach

## Context

The owner wants to run a shell command from any app. A command that opens a browser should only do that. Output belongs in a read-only Termi tab, and a long run in a tab of its own.

## Decision

A second system-wide shortcut, ⌃⌥⌘Space, opens a one-line bar in the companion process, which can appear over full-screen apps. Termi runs the command in a real terminal from the start and keeps it hidden. It gets a tab on output, failure or two silent seconds. Success without output leaves nothing.

Run through the user's login, interactive shell, for aliases and PATH. The screen is cleared and a private title sent before the command, so start-up output does not count.

Keys reach the command while it runs. With no shell behind it, no other command can be typed. Termi comes forward only if the app in front has not changed.

## Alternatives

### Capture output through a pipe, then show it

Programs drop colour and progress on a pipe, and passwords or prompts fail.

### Run in the front Finder window's folder

Needs permission to control Finder. Commands run in the home folder.

### Keep history on disk

Commands can hold secrets. History lasts until the companion process ends.

## Consequences

- Each command pays the shell's start-up time.
- A command that prints while opening a browser also leaves a tab.
- The shortcut works only while Termi runs.

## Evidence

- [Run rules and real-shell tests](../../src/run.rs)
- [Native smoke checks](../../companion/smoke.ts)
- Live run, 2027-01-01, one display: silent, alias, app-opening, long and failing commands each did as decided.

## Linked specs

- None.
