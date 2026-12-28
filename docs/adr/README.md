# Architecture decision records

Each record describes one decision, why it was made and what follows from it.
A record is not rewritten when a decision changes. A new one replaces it, and
the old one is marked as superseded.

| Record | Status |
|---|---|
| [0001: Grow the workspace by need](0001-grow-the-workspace-by-need.md) | Accepted |
| [0002: Handle-based backend contract](0002-handle-based-backend.md) | Accepted |
| [0003: Addresses as checked integers](0003-addresses-as-checked-integers.md) | Accepted |
| [0004: No BSD backend yet](0004-no-bsd-backend-yet.md) | Accepted |
| [0005: Pattern search, chunk size and candidate storage](0005-scanner-algorithms.md) | Accepted |
| [0006: Snapshot format](0006-snapshot-format.md) | Accepted |
| [0007: Application services in a crate of their own](0007-application-services.md) | Accepted |
| [0008: One background operation at a time in the terminal interface](0008-terminal-interface.md) | Accepted |
| [0009: Writing memory needs its own access and never changes protection](0009-writing-memory.md) | Accepted |
| [0010: One thread freezes all values](0010-freeze-scheduler.md) | Accepted |
| [0011: Protection changes are planned, limited and temporary](0011-changing-protection.md) | Accepted |
| [0012: Pointer paths are searched backwards with a sorted index](0012-pointer-search.md) | Accepted |
| [0013: Scan results are saved as text for one run of a process](0013-saved-scan-results.md) | Accepted |
| [0014: Agents reach chosen processes through a local MCP server](0014-access-for-agents.md) | Accepted |
| [0015: A window for one task](0015-a-window-for-one-task.md) | Accepted |
| [0016: The window remembers values by many paths](0016-remembered-values.md) | Accepted |

Records 0001 to 0008 refer to [version 1 of the PRD](../PRD-v1.md).
