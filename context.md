# Context map

Read this map, then relevant domain context only. Follow ancestor AGENTS.md instructions. Do not recursively load every link.

| Scope | Context | Language | Decisions |
|---|---|---|---|
| Repository | This file | [Domain language](docs/Language.md) | [ADRs](docs/adr/README.md) |

Add one row per business domain when needed, pointing to its local context.md. Domain files own purpose, boundaries, contracts, test commands and links to active specs. Technical packages link to owning domain; they do not duplicate its definitions. Shared contracts have one owner.

Small repo: describe purpose, boundaries and validation here. Split only when independent domains need separate loading.

## Active changes

- Tab strip: one row in tab-list order. [Stacked tab columns](docs/specs/stacked-tab-columns.md) is superseded.

Completed changes retain durable rationale through ADRs. No automatic deletion.

Companion session presentation and terminal-input limits: [ADR 0003](docs/adr/0003-glass-session-panel.md). Earlier rationale remains in [ADR 0002](docs/adr/0002-companion-session-actions.md). Music removal and companion shortcuts: [ADR 0006](docs/adr/0006-remove-music-add-companion-shortcuts.md). Agents window without the companion: [ADR 0007](docs/adr/0007-open-agents-window-without-companion.md). System-wide shortcut and hidden-window updates: [ADR 0008](docs/adr/0008-system-wide-agents-shortcut.md). Restoring lines after a resize: [ADR 0009](docs/adr/0009-two-step-resize-at-the-prompt.md). Shell commands from any app: [ADR 0010](docs/adr/0010-command-bar.md).

Terminal board: [spec](docs/specs/terminal-board.md) and [shared session identity decision](docs/adr/0004-shared-terminal-sessions.md).

Tree files open in nvim when installed: [ADR 0005](docs/adr/0005-open-tree-files-in-nvim.md).
