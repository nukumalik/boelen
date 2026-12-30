// k6 open-loop workload for Scenario 4: Read-Heavy API & Cache Stampede (95% GET / 5% PUT).
//
// Deterministic `stale_read == 0` check (per audit fix #4):
// Inside the SAME VU, each PUT returns a monotonic post-commit `version` (e.g. 42),
// and the same VU immediately issues a GET verifying `res.version >= 42`.
// Concurrent pre-commit GETs from other VUs never trigger false-positive stale reads.
import http from 'k6/http';
import { check } from 'k6';
import { Counter } from 'k6/metrics';

const BASE_URL = __ENV.TARGET_URL || 'http://127.0.0.1:8000';
const RATE = parseInt(__ENV.RATE || '500', 10);
const DURATION = __ENV.DURATION || '60s';
const WARMUP = __ENV.WARMUP || '15s';
const ITEM_ID = __ENV.ITEM_ID || '1';

const staleReads = new Counter('stale_reads');
const rywChecks = new Counter('read_your_writes_checks');

export const options = {
  scenarios: {
    warmup: {
      executor: 'constant-arrival-rate',
      rate: RATE,
      timeUnit: '1s',
      duration: WARMUP,
      preAllocatedVUs: Math.max(20, Math.ceil(RATE / 10)),
      maxVUs: Math.max(100, RATE),
      exec: 'runStampede',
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
      exec: 'runStampede',
      tags: { phase: 'measure' },
    },
  },
  thresholds: {
    stale_reads: ['count==0'],
  },
};

export function runStampede() {
  if (Math.random() < 0.05) {
    // 5% write -> commit -> immediate read-your-writes check in the SAME VU.
    const putRes = http.put(`${BASE_URL}/api/items/${ITEM_ID}`, '', {
      tags: { op: 'write' },
    });
    check(putRes, { 'put 200': (r) => r.status === 200 });
    if (putRes.status === 200) {
      const committedVersion = putRes.json('version');
      const getAfter = http.get(`${BASE_URL}/api/items/${ITEM_ID}`, {
        tags: { op: 'ryw_read' },
      });
      rywChecks.add(1);
      const observedVersion = getAfter.status === 200 ? getAfter.json('version') : -1;
      if (observedVersion < committedVersion) {
        staleReads.add(1);
      }
      check(getAfter, {
        'ryw version >= committed': () => observedVersion >= committedVersion,
      });
    }
  } else {
    // 95% hot read (stampede target)
    const res = http.get(`${BASE_URL}/api/items/${ITEM_ID}`, { tags: { op: 'read' } });
    check(res, { 'get 200': (r) => r.status === 200 });
  }
}
