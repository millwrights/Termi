# 0009. Two-step resize at a shell prompt

Status: accepted
Date: 2027-01-01
Deciders: fork owner for the need; Claude for the approach

## Context

Enlarging a pane and restoring it must bring its lines back. Two things lost them. The terminal library cuts lines below the cursor when rows shrink, and drifts when long lines rewrap. And a shell told of a new width moves up the rows its prompt took at the old width and erases down; once the text has rewrapped, that count is wrong. With a wrapped prompt, each toggle erased real output.

## Decision

Resize through `resize_in_place`, which keeps the top line of a part-filled screen, the bottom line of a full one, and a scrolled-back view.

When the width changes at a shell prompt, hold the rows still for 100 ms while the shell prints again. Growing breaks the wrapped screen rows, then rejoins the ones the shell left alone. Shrinking tells the shell first and resizes the grid after.

## Alternatives

### Shell integration that marks prompts

Exact, but needs code injected into each user's shell start-up.

### Keep the library's resize

Loses output on every toggle with a wrapped prompt.

## Consequences

- Every resize uses this, not only enlarging. Window drags at a prompt step every 100 ms.
- Growing a part-filled screen adds blank rows instead of pulling history down.
- A shell slower than 100 ms to redraw can still erase output.
- Programs other than shells redraw as they choose.

## Evidence

- [Round trip and redraw tests](../../src/term.rs)
- Live runs, 2027-01-01: zsh, with the owner's prompt and plain, restored exactly in every case tried; before, 4,192 characters became 4,017. macOS bash 3.2 restored a short prompt, but misprints a wrapped command line even when only the height changes.

## Linked specs

- None.
