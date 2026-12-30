// k6 open-loop workload for Scenario 3: Edge Defense (70/15/10/5 traffic mix).
//
// IMPORTANT AUDIT NOTE (chunked streaming trap):
// k6 uses Go's `net/http`, which automatically computes and sends `Content-Length`
// for string/ArrayBuffer bodies. Therefore the 5% oversized upload branch below
// tests `Content-Length` rejection (413), while genuine `Transfer-Encoding: chunked`
// streaming WITHOUT `Content-Length` is verified separately by the companion raw-socket
// script `benches/workloads/s3_chunked_verifier.py` invoked by `run_all.sh`.
import http from 'k6/http';
import { check } from 'k6';
import { Trend, Counter } from 'k6/metrics';

const BASE_URL = __ENV.TARGET_URL || 'http://127.0.0.1:8000';
const RATE = parseInt(__ENV.RATE || '500', 10);
const DURATION = __ENV.DURATION || '60s';
const WARMUP = __ENV.WARMUP || '15s';

const VALID_JWT = __ENV.VALID_JWT || 'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJiZW5jaCIsImlzcyI6ImJvZWxlbiIsImV4cCI6NDAwMDAwMDAwMH0.invalid_replace_in_run_all';
const EXPIRED_JWT = __ENV.EXPIRED_JWT || 'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJiZW5jaCIsImV4cCI6MTAwMDAwMDAwMH0.expired';
const ALG_NONE_JWT = 'eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJhdHRhY2tlciIsImV4cCI6NDAwMDAwMDAwMH0.';

const OVERSIZED_BODY = 'x'.repeat(72 * 1024); // > 64 KiB limit

const validUserLatency = new Trend('valid_user_latency_ms', true);
const edge401 = new Counter('edge_rejected_401');
const edge413 = new Counter('edge_rejected_413');
const edge429 = new Counter('edge_rejected_429');

export const options = {
  scenarios: {
    warmup: {
      executor: 'constant-arrival-rate',
      rate: RATE,
      timeUnit: '1s',
      duration: WARMUP,
      preAllocatedVUs: Math.max(20, Math.ceil(RATE / 10)),
      maxVUs: Math.max(100, RATE),
      exec: 'runEdge',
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
      exec: 'runEdge',
      tags: { phase: 'measure' },
    },
  },
};

function spoofedIp() {
  const a = Math.floor(Math.random() * 223) + 1;
  const b = Math.floor(Math.random() * 255);
  const c = Math.floor(Math.random() * 255);
  const d = Math.floor(Math.random() * 254) + 1;
  return `${a}.${b}.${c}.${d}`;
}

export function runEdge() {
  const r = Math.random();
  if (r < 0.70) {
    // 70% valid user traffic
    const res = http.get(`${BASE_URL}/api/protected`, {
      headers: { Authorization: `Bearer ${VALID_JWT}` },
      tags: { kind: 'valid' },
    });
    validUserLatency.add(res.timings.duration);
    check(res, { 'valid 200': (resp) => resp.status === 200 });
  } else if (r < 0.85) {
    // 15% invalid / expired / alg:none JWT
    const tok = Math.random() < 0.5 ? ALG_NONE_JWT : EXPIRED_JWT;
    const res = http.get(`${BASE_URL}/api/protected`, {
      headers: { Authorization: `Bearer ${tok}` },
      tags: { kind: 'bad_jwt' },
    });
    if (res.status === 401) edge401.add(1);
    check(res, { 'bad jwt 401': (resp) => resp.status === 401 });
  } else if (r < 0.95) {
    // 10% rate-limit burst with spoofed X-Forwarded-For (tests bounded IP map)
    const res = http.get(`${BASE_URL}/api/protected`, {
      headers: {
        Authorization: `Bearer ${VALID_JWT}`,
        'X-Forwarded-For': spoofedIp(),
        'X-Boelen-Spoof': '1',
      },
      tags: { kind: 'rl_spoof' },
    });
    if (res.status === 429) edge429.add(1);
    check(res, { 'rl 200 or 429': (resp) => resp.status === 200 || resp.status === 429 });
  } else {
    // 5% oversized upload (Content-Length path; chunked verified by s3_chunked_verifier.py)
    const res = http.post(`${BASE_URL}/api/upload`, OVERSIZED_BODY, {
      headers: {
        Authorization: `Bearer ${VALID_JWT}`,
        'Content-Type': 'application/octet-stream',
      },
      tags: { kind: 'oversized_cl' },
    });
    if (res.status === 413) edge413.add(1);
    check(res, { 'oversized 413': (resp) => resp.status === 413 });
  }
}
