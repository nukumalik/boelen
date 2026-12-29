# Contributing to Boelen

Thank you for contributing to Boelen. Before opening a pull request, please review our [Code of Conduct](./CODE_OF_CONDUCT.md) and the checks below.

## Development Setup

Follow [docs/how-to/dev-setup.md](./docs/how-to/dev-setup.md) to install:
- Rust toolchain (`rustc` + `cargo`, edition `2024`)
- A C11 compiler (`clang`, `gcc`, or `zig`)
- Python (`3.12` in CI; `3.11–3.15` supported locally)
- Optional: `uv`, `tiktoken`, `fastapi`, `uvicorn`, `psutil`, `oha`

## Local Checks

Run the same deterministic gates enforced by [.github/workflows/ci.yml](./.github/workflows/ci.yml):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

For benchmark and deterministic harness checks:

```bash
python benches/harness/token_ratio.py
python benches/harness/binary_size.py --max-mb 20
python benches/harness/run_all.py --mode smoke --output benches/results/bench-results.json
```

See [benches/README.md](./benches/README.md) for `--mode ci` and `--mode full` details.

## Submitting Changes

1. Fork the repository and create a branch from `main`.
2. Keep changes focused and include tests for compiler, runtime, ABI, or security behavior.
3. Never hardcode benchmark statuses (`PASS`, `READY`) or fake ratios; mark unavailable tools/features explicitly as `SKIPPED`.
4. Ensure formatting, clippy, and tests pass before opening a pull request.
5. Describe the change and any local verification results (including skipped checks) in the pull request template.

## License

By submitting a contribution to Boelen, you agree that your contribution will be dual-licensed under `MIT OR Apache-2.0`, matching [LICENSE-MIT](./LICENSE-MIT) and [LICENSE-APACHE](./LICENSE-APACHE).
