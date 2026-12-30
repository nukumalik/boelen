// k6 workload for Scenario 5 (concurrent async FastAPI mode):
// Runs heavy /compute requests alongside lightweight /ping requests to verify
// that `release_gil=True` keeps /ping p99 tail latency flat.
import http from 'k6/http';
import { check } from 'k6';
import { Trend } from 'k6/metrics';

const BASE_URL = __ENV.TARGET_URL || 'http://127.0.0.1:8000';
const DURATION = __ENV.DURATION || '30s';
const COMPUTE_N = __ENV.COMPUTE_N || '50000';

const pingLatency = new Trend('ping_latency_ms', true);

export const options = {
  scenarios: {
    ping_probe: {
      executor: 'constant-arrival-rate',
      rate: 100,
      timeUnit: '1s',
      duration: DURATION,
      preAllocatedVUs: 10,
      maxVUs: 50,
      exec: 'runPing',
    },
    heavy_compute: {
      executor: 'constant-vus',
      vus: 4,
      duration: DURATION,
      exec: 'runCompute',
    },
  },
};

export function runPing() {
  const res = http.get(`${BASE_URL}/ping`, { tags: { endpoint: 'ping' } });
  pingLatency.add(res.timings.duration);
  check(res, { 'ping 200': (r) => r.status === 200 });
}

export function runCompute() {
  const res = http.get(`${BASE_URL}/compute?n=${COMPUTE_N}`, { tags: { endpoint: 'compute' } });
  check(res, { 'compute 200': (r) => r.status === 200 });
}
