// k6 open-loop workload for Scenario 2: Mixed Workload & Amdahl Curve (Strangler-Fig).
// Parameterized by NATIVE_TRAFFIC_RATIO (0.0 | 0.2 | 0.5 | 0.8).
import http from 'k6/http';
import { check } from 'k6';
import { Trend } from 'k6/metrics';

const BASE_URL = __ENV.TARGET_URL || 'http://127.0.0.1:8000';
const RATE = parseInt(__ENV.RATE || '500', 10);
const DURATION = __ENV.DURATION || '60s';
const WARMUP = __ENV.WARMUP || '15s';
const NATIVE_RATIO = parseFloat(__ENV.NATIVE_TRAFFIC_RATIO || '0.0');

const nativeLatency = new Trend('native_latency_ms', true);
const pyLatency = new Trend('py_latency_ms', true);

export const options = {
  scenarios: {
    warmup: {
      executor: 'constant-arrival-rate',
      rate: RATE,
      timeUnit: '1s',
      duration: WARMUP,
      preAllocatedVUs: Math.max(20, Math.ceil(RATE / 10)),
      maxVUs: Math.max(100, RATE),
      exec: 'runMixed',
      tags: { phase: 'warmup' },
    },
    measure: {
      executor: 'constant-arrival-rate',
      rate: RATE,
      timeUnit: '1s',
      startTime: WARMUP,
      duration: DURATION,
      preAllocatedVUs: Math.max(20, Math.ceil(RATE / 10)),
      maxVUs: Math.max(100, RATE),
      exec: 'runMixed',
      tags: { phase: 'measure' },
    },
  },
};

export function runMixed() {
  const isNative = Math.random() < NATIVE_RATIO;
  if (isNative) {
    const res = http.get(`${BASE_URL}/native/hello`, { tags: { tier: 'native' } });
    if (__ENV.PHASE !== 'warmup') {
      nativeLatency.add(res.timings.duration);
    }
    check(res, { 'native 200': (r) => r.status === 200 });
  } else {
    const res = http.get(`${BASE_URL}/py/hello`, { tags: { tier: 'py' } });
    if (__ENV.PHASE !== 'warmup') {
      pyLatency.add(res.timings.duration);
    }
    check(res, { 'py 200': (r) => r.status === 200 });
  }
}
