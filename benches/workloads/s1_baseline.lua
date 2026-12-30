-- wrk2 open-loop baseline script for Scenario 1 (100% @py "Hello JSON", no cache).
-- Example:
--   wrk2 -t2 -c32 -d60s -R500 --latency -s benches/workloads/s1_baseline.lua http://127.0.0.1:8000

wrk.method = "GET"
wrk.path = "/py/hello"
wrk.headers["Accept"] = "application/json"
