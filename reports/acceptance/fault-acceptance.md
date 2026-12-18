# Fault Acceptance Report — Cross-Process Core

Date: 2026-12-19 (Asia/Shanghai)  
Implementation commit: `189c482`  
Baseline: `5288d0e`

## Disposition

The core engine now has repeatable cross-process evidence for abrupt-process
recovery, writer exclusion, task requeue, generation reconciliation, and
persisted reader leases. The tests assert conservative behavior: a crashed
candidate never replaces the active generation, and a live lease prevents
retired-generation cleanup until it expires.

This closes the cross-process portion of the `REL-02` fault-acceptance gap at
the engine boundary. It does not close realistic-corpus quality, performance,
packaging, or native cross-platform GPUI acceptance.

## Reproduce

Run from the repository root on Windows PowerShell:

```powershell
$env:CARGO_TARGET_DIR = "D:\Workspace\lawyer\target"
cargo test -p lawkb-engine
cargo clippy -p lawkb-engine --all-targets -- -D warnings
```

Focused command:

```powershell
cargo test -p lawkb-engine fault_acceptance:: -- --nocapture --test-threads=1
```

Local Windows results for `189c482`:

- `cargo test -p lawkb-engine`: 39 passed, 0 failed.
- `cargo test -p lawkb-engine fault_acceptance:: -- --nocapture --test-threads=1`:
  6 passed, 0 failed.
- `cargo clippy -p lawkb-engine --all-targets -- -D warnings`: passed.
- `cargo fmt --all -- --check`: passed.

## Coverage Matrix

| Fault / recovery guarantee | Cross-process test | Observable result |
|---|---|---|
| Second writer is rejected while another process owns the workspace | `cross_process_writer_lock_rejects_peer_and_recovers_after_crash` | Peer receives `WorkspaceBusy`; a normal release and an abrupt process exit both allow the next process to open |
| A running task left by a terminated process is recoverable | `cross_process_crashed_running_task_is_requeued` | Reopen exposes `running`; recovery requeues the same task ID; idempotency key returns that same ID |
| A fully committed LanceDB table whose SQLite verification was interrupted is reconciled | `cross_process_committed_table_is_promoted_once_after_crash` | Recovery verifies and activates it once; a second recovery has no side effects; document blocks and hybrid search remain available |
| An interrupted partial table never replaces the active generation | `cross_process_partial_or_missing_generation_never_replaces_active` (`crash-partial-table`) | Recovery marks and recycles the candidate; original active generation remains selected |
| A building row with no committed table never replaces the active generation | `cross_process_partial_or_missing_generation_never_replaces_active` (`crash-building-row`) | Recovery marks and recycles the candidate; original active generation remains selected |
| A crashed reader lease survives restart and protects a retired generation until expiry | `cross_process_crashed_reader_lease_pins_retired_then_expires` | Before expiry the retired generation is kept; after expiry it is recycled; the active generation is never removed |

The child process runs the same test executable in a dedicated helper mode and
terminates with `std::process::exit` without unwinding. The independent process
boundary is real; only the production code paths needed to create each
persistent state are arranged by the helper.

## Existing In-Process Complements

These pre-existing tests remain useful for faster deterministic coverage and
were included in the full package run:

- `second_writer_is_rejected_and_lock_is_released_on_drop`
- `interrupted_running_tasks_are_requeued_with_same_identity`
- `committed_table_before_sqlite_verify_is_reconciled_once`
- `interrupted_before_table_commit_is_failed_without_active_switch`
- `retry_with_timeout_that_already_committed_does_not_append_twice`
- `retired_generation_stays_while_leased_then_recycles_but_active_is_kept`
- `expired_reader_lease_does_not_pin_retired_generation`

## Remaining Risks

- The tests model application-process crashes with abrupt process exit. Power
  loss, kernel/VM failure, filesystem corruption, and storage-controller lies
  need separate storage-level fault injection.
- Disk-full, read-only filesystem, permission failure, antivirus contention,
  network filesystem locking, and multi-host concurrency are not covered.
- The recovery tests run against local Windows storage here. GitHub Actions
  should run the same package tests on Linux and macOS, but this report does
  not claim local native verification on those hosts.
- Worker-to-engine crash boundaries, desktop shutdown behavior, and signed
  package upgrade/rollback remain separate acceptance surfaces.
- No performance threshold is claimed. Large-corpus recovery time, lease sweep
  duration, and memory high-water marks still need benchmark evidence.
