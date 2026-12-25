# Telostate Positioning

Telostate is the host-agnostic custodian for long-running runtime state and
long-term goal closure. It persists exactly one state triad per tracked goal:
`<Origin S0, Working St, Telos S*>`. The crate owns custody, atomic state
transitions, epoch archives, and closure judgments; host runtimes own workflow
execution and policy decisions.

## Implemented custody surface

The Rust `StateCustodyPort` (`telostate::ports`) and the matching
`telostate.runtime.v1` operations expose the host-neutral custody verbs:

| Port operation | Custody semantics |
| --- | --- |
| `commit_generation` | Atomically archives the current `<S0, St, S*>` generation and seals the next epoch-scoped `S0'` inside one immediate SQLite transaction. `expected_epoch`, when supplied, is checked inside the same transaction so stale generation commits fail closed with `generation_conflict`. Replacement closure conditions are validated against the complete resulting condition namespace before the prior epoch is archived or the new generation is written. |
| `rollback_generation` | Atomically discards polluted `St` back to the current `S0`, clears any blocker, preserves `S0` and `S*`, and increments the epoch rewind counter inside one immediate SQLite transaction. `expected_epoch` supplies the same stale-write guard. |
| `sync_active_rework_preconditions` | Synchronizes the caller-authoritative set of active rework items into `S*` as closure preconditions. Unchanged entries keep bound evidence across restart/recovery synchronization; changed entries reset evidence; an empty set clears no-longer-active items. Duplicate identifiers and collisions with baseline goal conditions fail closed. |
| `begin_active_rework` | Enforces the lifecycle guard before a host starts a repair attempt: the triad must exist, be non-terminal, and currently be `active`; optional epoch guards use the same conflict rule. Waiting triads fail with `rework_precondition_failed`. |
| `judge_goal_closure` | Produces a pure closure judgment for `S*`: `blocked`, `ready_to_close`, `closed`, or `terminal`, with unsatisfied and missing-evidence condition identifiers across baseline goal conditions and active rework preconditions. The host-supplied baseline-regression fact is part of the judgment input; Telostate does not invent or evaluate runtime policy. |

The active closure-condition namespace is the union of baseline goal conditions
and retained active rework preconditions. `create_triad`,
`sync_active_rework_preconditions`, `advance_epoch`, and `commit_generation`
validate that complete resulting namespace before durable mutation: identifiers
must be non-empty, duplicates are rejected, and a baseline/rework collision is
rejected. Replacing baseline conditions does **not** implicitly clear retained
active rework; hosts must explicitly synchronize an empty or changed rework set
when the repair is no longer active. A rejected generation therefore leaves the
current epoch, archive lineage, working state, and bound evidence unchanged.

The legacy operation names `advance_epoch` and `rewind_to_origin` remain
available as the lower-level epoch and working-state transitions. The newer
custody verbs make the generation contract explicit and add optional
compare-and-guard epochs without introducing a new storage backend.

## Read-only observation surface

`ObservationSnapshotPort`, the `export_observation_snapshot` protocol
operation, and the `telostate snapshot` CLI command export a read-only
`ObservationSnapshot` for probe collection. The snapshot contains only plain
serde data owned by Telostate and adds no probe-specific crate dependency.

Core fields include:

- `goal_closed` — whether the triad is in the terminal `closed` state;
- `current_epoch` — the active `<S0, St, S*>` generation number;
- `archived_epochs`, `archived_epoch_count`, and `generation_count` — the
  complete persisted generation lineage visible to the state machine;
- `rewind_count` — rollbacks in the current epoch;
- `total_rewind_count` — rollbacks across archived epochs plus the current
  epoch;
- closure metrics — total condition count (baseline goal conditions plus active
  rework preconditions), satisfied count, evidence-bound count, unsatisfied
  count, and missing-evidence count;
- working-state metrics — slot count, slot capacity, and blocker presence.

External observability probes may collect this surface through the NDJSON
protocol, the CLI, or the Go SDK. Probe adaptation, metric naming, scheduling,
and aggregation belong to those probes, not to Telostate.

## Integration boundary

Telostate has no dependency on host-runtime- or probe-specific crates, and it
contains no workflow-gate execution, probe scraping, metric aggregation, or
caller-orchestration logic. Integration is one-way adaptation at the caller: a
host runtime may adapt its custody needs to `StateCustodyPort`, and an
observability probe may adapt `ObservationSnapshot` into measurements.

The dependency invariant is verifiable with:

```sh
cargo tree --workspace --edges normal
```

The resulting normal dependency tree must contain only Telostate and its
public third-party crates.

## Verification and publication boundary

The implemented delivery checks are `./scripts/verify.sh` and
`cargo publish --dry-run`. Passing output is evidence for the checked revision
only; it is not a substitute for host integration evidence or a release
approval.
