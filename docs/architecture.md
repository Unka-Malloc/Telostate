# Telostate Architecture

Telostate is a host-agnostic Rust state engine (`telostate` crate and CLI binary) with a Go client SDK (`sdk/go`). It persists long-running agent execution state as the `<Origin S0, Working St, Telos S*>` triad in SQLite (WAL mode).

## State Triad

Every tracked execution record (`TriadRecord`) holds a `telos_id`, a lifecycle `status` (`active`, `waiting`, `closed`, or `abandoned`), and three state anchors:

- **Origin (`OriginState`, `S0`)** — epoch-scoped starting baseline containing `epoch`, `summary`, optional `baseline_ref`, and non-regression `invariants`. `S0` is read-only within an epoch; advancing the baseline requires an explicit `advance_epoch` transition, which writes the completed epoch to `telostate_epoch_archives` before replacing `S0` with the next epoch.
- **Working (`WorkingState`, `St`)** — single capacity-bounded cache unifying continuation frontier (`focus`, optional `blocker`) and key-value `slots` (`DEFAULT_MAX_WORKING_SLOTS = 32`, minimum `1`). Each slot tracks `value`, `revision`, and `touched_seq`; overflowing `max_slots` evicts the least-recently touched entry. `rewind_to_origin` clears polluted working state back to `S0` while preserving `S0` and `S*`.
- **Telos (`TelosSpec`, `S*`)** — concise `objective`, `revision`, explicit baseline `ClosureCondition` entries (`condition_id`, `description`, `satisfied`, optional `evidence_ref` and `evidence_digest`), and caller-synchronized active `rework_preconditions` using the same evidence-bound shape. `try_close` transitions to `closed` only when every baseline condition and active rework precondition is satisfied with bound evidence and no `S0` baseline regression is reported.

## Persistence

`Store` (`crates/telostate/src/store.rs`) wraps SQLite via `rusqlite` (`bundled`, `fallible_uint`) configured with:

- `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000ms`.
- Two tables: `telostate_triads` (indexed by `status`) and `telostate_epoch_archives` (`PRIMARY KEY (telos_id, epoch)`, `ON DELETE CASCADE` on `telos_id`).
- State transitions execute inside `IMMEDIATE` transactions (`with_immediate_tx`).

## Custody and Observation Ports

`telostate::ports` defines two host-neutral, object-safe ports over types owned
by this crate:

- `StateCustodyPort` — `commit_generation`, `rollback_generation`,
  `begin_active_rework`, `sync_active_rework_preconditions`, and
  `judge_goal_closure`. Generation commits and rollbacks execute inside
  immediate SQLite transactions. Their optional `expected_epoch`
  compare-and-guard is checked in the same transaction and mismatches fail
  closed with `generation_conflict`. `begin_active_rework` accepts only active,
  non-terminal triads; waiting triads fail with `rework_precondition_failed`.
  Active rework synchronization replaces the caller-authoritative active set in
  `S*`, preserves evidence for unchanged entries, resets evidence for changed
  entries, and allows an empty set for cleared work. Closure judgment is
  read-only and reports `blocked`, `ready_to_close`, `closed`, or `terminal`
  plus baseline and rework precondition details.
- `ObservationSnapshotPort` — `export_observation_snapshot`, a read-only
  snapshot for external probes. It contains `goal_closed`, `current_epoch`, the
  archived epoch lineage, current-epoch and total rollback counts, closure
  counts, and working-state counts. The port uses only Telostate serde types;
  external observability consumers adapt it outside this crate, so Telostate
  has no probe-specific dependency.

## Protocol & Binaries

- **CLI (`crates/telostate/src/bin/telostate.rs`)**: supports `serve`, `create`, `patch`, `evidence`, `close`, `rewind`, `advance-epoch`, `commit-generation`, `rollback-generation`, `begin-rework`, `sync-rework-preconditions`, `judge-closure`, `snapshot`, and `anchor` against `--db <sqlite-path>`.
- **Wire protocol (`telostate.runtime.v1`, `crates/telostate/src/protocol.rs`)**: NDJSON request/response envelopes on stdin/stdout when running `telostate serve --db <path>`.
  - Request: `{"protocol":"telostate.runtime.v1","id":<u64>,"op":"<name>","payload":{...}}`
  - Response: `{"protocol":"telostate.runtime.v1","id":<u64>,"ok":<bool>,"result":...,"error":{"code":"...","reason":"..."}}`
  - Operations: `describe`, `create_triad`, `get_triad`, `patch_working`, `record_evidence`, `try_close`, `rewind_to_origin`, `advance_epoch`, `commit_generation`, `rollback_generation`, `begin_active_rework`, `sync_active_rework_preconditions`, `judge_goal_closure`, `export_observation_snapshot`, `export_anchor`, `list_archives`.
  - Error codes: `invalid_request`, `protocol_mismatch`, `not_found`, `origin_immutable`, `terminal_state`, `evidence_required`, `baseline_regression`, `unsatisfied_conditions`, `unsupported_operation`, `invalid_argument`, `generation_conflict`, `rework_precondition_failed`, `storage_error`, `invalid_payload`.
- **Go SDK (`sdk/go`, module `github.com/Unka-Malloc/Telostate/sdk/go`)**: spawns `telostate serve --db <path>` and drives the `telostate.runtime.v1` NDJSON protocol, including the generation-custody and observation-snapshot operations.

## Scope Boundary

Telostate owns runtime state custody, epoch archival, working-cache eviction/rewind, and evidence-gated goal closure. It does not execute workflow strategies, evaluate dynamic rule sets, run host-specific workflow gates, or implement probe-specific adaptation. Normal Rust dependencies are limited to public third-party crates; host and observability integrations are implemented by callers rather than imported by Telostate.
