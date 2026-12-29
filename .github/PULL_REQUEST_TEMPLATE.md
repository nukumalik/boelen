## Summary

What changed and why?

## Related issues

- Fixes #

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `python benches/harness/token_ratio.py` (or note `SKIPPED` reason)
- [ ] `python benches/harness/binary_size.py --max-mb 20` (or note `SKIPPED` reason)
- [ ] `python benches/harness/run_all.py --mode smoke --output benches/results/bench-results.json`

## Notes

List any skipped checks, benchmark impact, or ABI/security considerations.
