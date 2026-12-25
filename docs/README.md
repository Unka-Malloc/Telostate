# Telostate documentation

Telostate is a host-agnostic runtime state and goal-closure custodian built on
the `<Origin S0, Working St, Telos S*>` triad. This directory is the
documentation entry point; the repository README is the short overview.

## Documents

- [Repository README](../README.md) — what the project is, how to run it, and
  how to verify it.
- [Architecture](architecture.md) — the state triad, SQLite persistence, `telostate.runtime.v1` NDJSON protocol, Go SDK, and custody boundaries.
- [Positioning](POSITIONING.md) — the implemented custody ports, read-only observation surface, dependency invariant, and integration boundary.
- [Agent rules](../AGENTS.md) — hard boundaries for Agents working on this
  repository.

## Verification

Run the single delivery entry point from the repository root:

```sh
./scripts/verify.sh
```

The script runs formatting, clippy, the Rust workspace tests, a release build,
and the Go SDK integration tests against the built binary. A blocked or
unexecuted check is reported as unverified, not as a pass.

## Design boundary

Telostate owns runtime state custody and goal-closure evaluation. It owns
neither workflow strategy execution nor dynamic rule calculus.
