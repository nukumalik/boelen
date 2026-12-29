# How to Replay an Epoch Crash Snapshot

Use `boelen replay <id>` to load and inspect a recorded `.bcrash` snapshot saved by `boelen_rt::CrashSnapshot`.

## Prerequisites

- A crash snapshot file located at `.boelen/crashes/<id>.bcrash` relative to your current working directory.

## Inspect a Crash Snapshot

Pass the crash ID (the filename without `.bcrash`):

```bash
boelen replay <id>
```

`boelen replay` calls `boelen_rt::CrashSnapshot::load` and prints:

- `epoch_id`
- `id`
- `error`
- Recorded `fields` as key-value pairs (sensitive keys matching secret-redaction rules are replaced during `CrashSnapshot::new_redacted`)

> [!NOTE]
> **Current v0.1 scope:** `boelen replay` inspects and prints the stored key-value metadata from `.boelen/crashes/<id>.bcrash`. It does **not** yet restore binary epoch arena memory or re-execute application code.

## Troubleshooting

- If the command exits with code `1`, verify that `.boelen/crashes/<id>.bcrash` exists in the current directory and matches the exact `<id>` passed on the command line (without the `.bcrash` extension).
- Note that `CrashSnapshot::load` uses the `<id>` argument passed to the command rather than any `id=` line inside the file, and `CrashSnapshot::save` does not escape embedded newlines in values.

## Related Documentation

- [CLI Reference](../reference/cli.md)
- [Runtime Model Explanation](../explanation/runtime-model.md)
- [`boelen-rt` Crate Reference](../reference/crates/boelen-rt.md)
