# Agent rules for Telostate

## Boundary (hard rule)

Telostate is the host-agnostic custodian for runtime state and goal closure,
modeled strictly as the state triad `<Origin S0, Working St, Telos S*>`:

- **Origin (`S0`)** is strictly read-only within an epoch. Updating the
  baseline requires an explicit `advance_epoch` transition, which archives the
  completed epoch before sealing the new `S0'`.
- **Working (`St`)** unifies continuation frontier and live working memory into
  a single capacity-bounded key-value cache with explicit focus and blocker
  state. Polluted working state can be discarded back to `S0` via
  `rewind_to_origin` without losing `S0` or `S*`.
- **Telos (`S*`)** stays minimal: a concise objective statement plus explicit,
  evidence-bound closure conditions. Closure is refused whenever any condition
  lacks evidence or `S0` baseline regression is reported.
- Telostate owns neither workflow strategy execution nor dynamic rule calculus.

## Environment fidelity (hard rule)

Agent infrastructure never launches an agent or resident runtime child with an
empty or minimal "no variables" environment — the user's machine is the source
of truth. Subprocesses inherit the real host environment plus explicit
overrides.

## Verify

`scripts/verify.sh` — `cargo fmt`, `cargo clippy`, `cargo test`, release binary
build, and Go SDK integration tests against the built `telostate` binary.

## Signature ordering (hard rule)

Finish the implementation and `scripts/verify.sh` and publication self-checks
before requesting any signature, unlock or blessing.
