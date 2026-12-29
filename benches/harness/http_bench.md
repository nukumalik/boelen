# HTTP/JSON Benchmark Guide (`benches/harness`)

Run a single-core JSON echo comparison between Boelen `@native` and FastAPI/Uvicorn:

```bash
# 1. Start Boelen server
boelen dev --host 127.0.0.1 --port 8000

# 2. Benchmark POST /checkout with oha or wrk
oha -n 10000 -c 32 -m POST -H "content-type: application/json" \
  -d '{"price":100.0,"qty":2,"discount_pct":10.0}' \
  http://127.0.0.1:8000/checkout
```

Target v0.1 (`spec.md §11.5`):
- Cold start (`@native` CLI/API): `< 40 ms`
- Baseline RSS (`Core Cell`): `< 25 MB`
- Binary size (`--release`): `< 20 MB`
- Throughput HTTP/JSON: `>= 5x` FastAPI/Uvicorn
