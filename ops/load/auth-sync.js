// Load test: sign in, then submit one observation per iteration.
// Run only against a staging environment with synthetic accounts. Never against production.
// Required environment: BASE_URL, LOAD_USER, LOAD_PASSWORD, LOAD_DEVICE, LOAD_UNIT.
import http from 'k6/http';
import { check, sleep } from 'k6';

export const options = {
  stages: [
    { duration: '1m', target: 20 },
    { duration: '3m', target: 20 },
    { duration: '30s', target: 0 },
  ],
  thresholds: {
    http_req_failed: ['rate<0.01'],
    'http_req_duration{name:login}': ['p(95)<800'],
    'http_req_duration{name:sync}': ['p(95)<1200'],
  },
};

const BASE = __ENV.BASE_URL || 'https://localhost:8443';
const JSON_HEADERS = { 'Content-Type': 'application/json', 'x-nirapad-client': 'native' };

export default function () {
  const login = http.post(
    `${BASE}/v1/auth/login`,
    JSON.stringify({ username: __ENV.LOAD_USER, password: __ENV.LOAD_PASSWORD }),
    { headers: JSON_HEADERS, tags: { name: 'login' } },
  );
  check(login, { 'login ok': (r) => r.status === 200 });
  const body = login.json();
  if (!body || !body.token) {
    sleep(1);
    return;
  }
  const headers = {
    ...JSON_HEADERS,
    Authorization: `Bearer ${body.token}`,
    'x-csrf-token': body.csrf_token,
  };
  const observation = {
    client_id: `k6-${__VU}-${__ITER}-${Date.now()}`,
    unit_id: Number(__ENV.LOAD_UNIT),
    observed_at: Math.floor(Date.now() / 1000),
    payload: { level_m: '1.5' },
  };
  const sync = http.post(
    `${BASE}/v1/sync/observations`,
    JSON.stringify({ device_uuid: __ENV.LOAD_DEVICE, observations: [observation] }),
    { headers, tags: { name: 'sync' } },
  );
  check(sync, { 'sync accepted': (r) => r.status === 200 || r.status === 409 });
  sleep(1);
}
