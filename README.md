# Telostate

**Telostate — Runtime State & Goal-Closure Custodian (`<Origin S0, Working St, Telos S*>`).**

A host-agnostic Rust state engine and Go SDK that preserves the three irreducible state anchors of long-running agent execution in SQLite (WAL):

1. **Origin (`S0`)** — epoch-immutable starting baseline (`summary`, `baseline_ref`, non-regression `invariants`). Advances only via explicit `advance_epoch` archival.
2. **Working (`St`)** — single capacity-bounded working cache unifying continuation frontier (`focus`, explicit `blocker`) and live key-value working slots (LRU-evicted on overflow, rewindable to `S0` via `rewind_to_origin`).
3. **Telos (`S*`)** — concise objective plus explicit closure conditions (`ClosureCondition`), each satisfied only by bound evidence without `S0` baseline regression.

## State

`telostate` `0.1.0` provides the implemented Rust library crate, `telostate`
CLI binary (speaking `telostate.runtime.v1` NDJSON over stdin/stdout), and Go
SDK (`sdk/go`), ready for standalone packaging and publication. Run the
verification script below to check the current tree.

## Run

```sh
cargo run --locked --bin telostate -- serve --db /tmp/telostate.db
```

The `serve` subcommand speaks the `telostate.runtime.v1` NDJSON protocol on
stdin/stdout. Use `--help` for the one-shot subcommands (`create`, `patch`,
`evidence`, `close`, `rewind`, `advance-epoch`, `anchor`).

## Documentation

See [`docs/README.md`](docs/README.md) for the architecture, custody rules, and
the documentation entry point.

## License

AGPL-3.0-or-later. See [`LICENSE`](LICENSE).

## Verify

```sh
./scripts/verify.sh
```
