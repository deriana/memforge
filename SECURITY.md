# Security policy

Only the latest release gets fixes. At the moment, that is version 0.1.

## Reporting a vulnerability

Please do not open a public issue for a vulnerability. Use GitHub's private
vulnerability reporting, under *Security → Report a vulnerability* in this
repository.

Relevant reports include memory unsafety, malformed input from an inspected
process that crashes or misleads MemForge, and any way to make MemForge change
a process without being asked to, or gain access that the operating system would have denied.

The [audit](docs/security-audit.md) lists what is already known.
The [security model](docs/security-model.md) describes what MemForge does and
does not protect against.
