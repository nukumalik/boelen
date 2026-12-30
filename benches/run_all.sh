#!/usr/bin/env bash
# Boelen 5-scenario fair-play benchmark orchestrator (docs/project/benchmark-spec.md).
#
# Rules enforced:
# - CPU pinning via SUT_CPUS / LOADGEN_CPUS (never hardcoded 4-7; safe on 4-vCPU hosts).
# - Single SUT per session via Docker Compose `--profile`.
# - Open-loop load generator (k6 constant-arrival-rate; wrk2 supported for S1).
# - 15s warm-up + 60s measurement + 3 repetitions by default.
# - Boelen server built strictly with `--release` (build flags recorded in JSON metadata).
# - S3 runs companion raw-socket `s3_chunked_verifier.py` for genuine chunked 413 checks.
# - Outputs `benches/results/<scenario>/<timestamp>.json`.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

SUT_CPUS="${SUT_CPUS:-0-3}"
LOADGEN_CPUS="${LOADGEN_CPUS:-4-7}"
WARMUP="${WARMUP:-15s}"
DURATION="${DURATION:-60s}"
REPS="${REPS:-3}"
RATE="${RATE:-500}"
SCENARIO="${1:-all}"
SUT="${2:-boelen}"
JWT_SECRET="${JWT_SECRET:-boelen-bench-secret-do-not-use-in-prod}"
TIMESTAMP="$(date -u +%Y%m%dT%H%M%SZ)"

compose() {
  SUT_CPUS="${SUT_CPUS}" LOADGEN_CPUS="${LOADGEN_CPUS}" \
    docker compose -f "${SCRIPT_DIR}/docker-compose.yml" "$@"
}

write_metadata() {
  local scenario="$1"
  local out_file="$2"
  local exact_cmd="$3"
  local commit_sha
  commit_sha="$(git -C "${REPO_ROOT}" rev-parse --short HEAD 2>/dev/null || echo unknown)"
  local cpu_model
  cpu_model="$(grep -m1 'model name' /proc/cpuinfo 2>/dev/null | cut -d: -f2- | xargs || uname -p)"
  local governor
  governor="$(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null || echo unknown)"
  cat > "${out_file}" <<EOF
{
  "scenario": "${scenario}",
  "sut": "${SUT}",
  "timestamp_utc": "${TIMESTAMP}",
  "commit_sha": "${commit_sha}",
  "exact_command": "${exact_cmd}",
  "build_profile": "release",
  "rustflags": "${RUSTFLAGS:-}",
  "cargo_lto": "${CARGO_PROFILE_RELEASE_LTO:-default}",
  "cargo_codegen_units": "${CARGO_PROFILE_RELEASE_CODEGEN_UNITS:-default}",
  "hardware": {
    "os": "$(uname -s)",
    "kernel": "$(uname -r)",
    "arch": "$(uname -m)",
    "cpu_model": "${cpu_model}",
    "cpu_governor": "${governor}",
    "sut_cpuset": "${SUT_CPUS}",
    "loadgen_cpuset": "${LOADGEN_CPUS}"
  },
  "cycle": {
    "warmup": "${WARMUP}",
    "duration": "${DURATION}",
    "repetitions": ${REPS},
    "rate_rps": ${RATE}
  }
}
EOF
}

wait_health() {
  local url="$1"
  for _ in $(seq 1 60); do
    if curl -fsS "${url}/health" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.5
  done
  echo "ERROR: ${url}/health did not become ready" >&2
  return 1
}

run_k6_scenario() {
  local scenario="$1"
  local script="$2"
  local target_url="$3"
  local extra_env=("${@:4}")
  local out_dir="${SCRIPT_DIR}/results/${scenario}"
  mkdir -p "${out_dir}"

  write_metadata "${scenario}" "${out_dir}/${TIMESTAMP}.meta.json" \
    "SUT_CPUS=${SUT_CPUS} LOADGEN_CPUS=${LOADGEN_CPUS} WARMUP=${WARMUP} DURATION=${DURATION} REPS=${REPS} RATE=${RATE} $0 ${scenario} ${SUT}"

  for rep in $(seq 1 "${REPS}"); do
    local summary="${out_dir}/${TIMESTAMP}.${SUT}.rep${rep}.json"
    echo "[${scenario}] sut=${SUT} rep=${rep}/${REPS} -> ${summary}"
    local env_args=(-e "TARGET_URL=${target_url}" -e "RATE=${RATE}" -e "WARMUP=${WARMUP}" -e "DURATION=${DURATION}")
    for kv in "${extra_env[@]}"; do
      env_args+=(-e "${kv}")
    done
    compose --profile loadgen run --rm "${env_args[@]}" k6 \
      run --summary-export "/results/${scenario}/${TIMESTAMP}.${SUT}.rep${rep}.json" "/workloads/${script}"
  done
}

start_sut() {
  local mode="$1"
  BENCH_MODE="${mode}" compose --profile "${SUT}" up -d --build
  if [[ "${SUT}" == "nginx-granian" ]]; then
    wait_health "http://127.0.0.1:8080"
    TARGET_URL="http://nginx:8080"
    HOST_URL="http://127.0.0.1:8080"
  else
    wait_health "http://127.0.0.1:8000"
    TARGET_URL="http://${SUT}:8000"
    HOST_URL="http://127.0.0.1:8000"
  fi
}

stop_sut() {
  compose --profile "${SUT}" down --remove-orphans >/dev/null 2>&1 || true
}

run_one() {
  local sc="$1"
  case "${sc}" in
    s1)
      start_sut s1
      run_k6_scenario s1 s1_baseline.js "${TARGET_URL}"
      stop_sut
      ;;
    s2)
      start_sut s2
      for ratio in 0.0 0.2 0.5 0.8; do
        run_k6_scenario "s2_ratio_${ratio}" s2_mixed_amdahl.js "${TARGET_URL}" "NATIVE_TRAFFIC_RATIO=${ratio}"
      done
      stop_sut
      ;;
    s3)
      start_sut s3
      local valid_jwt
      valid_jwt="$(python3 -c "import sys; sys.path.insert(0, '${SCRIPT_DIR}/workloads'); import s3_chunked_verifier as v; print(v.make_hs256_jwt('${JWT_SECRET}'))")"
      run_k6_scenario s3 s3_edge_defense.js "${TARGET_URL}" "VALID_JWT=${valid_jwt}"
      python3 "${SCRIPT_DIR}/workloads/s3_chunked_verifier.py" \
        --url "${HOST_URL}/api/upload" --jwt-secret "${JWT_SECRET}" \
        > "${SCRIPT_DIR}/results/s3/${TIMESTAMP}.${SUT}.chunked.json"
      curl -fsS "${HOST_URL}/_bench/metrics" > "${SCRIPT_DIR}/results/s3/${TIMESTAMP}.${SUT}.metrics.json" || true
      stop_sut
      ;;
    s4)
      start_sut s4
      run_k6_scenario s4 s4_stampede.js "${TARGET_URL}"
      curl -fsS "${HOST_URL}/_bench/metrics" > "${SCRIPT_DIR}/results/s4/${TIMESTAMP}.${SUT}.metrics.json" || true
      stop_sut
      ;;
    s5)
      python3 "${SCRIPT_DIR}/fixtures/compute_kernels/run_s5.py" \
        --output "${SCRIPT_DIR}/results/s5/${TIMESTAMP}.json"
      ;;
    all)
      for s in s1 s2 s3 s4 s5; do
        run_one "${s}"
      done
      ;;
    *)
      echo "Usage: $0 [s1|s2|s3|s4|s5|all] [boelen|uvicorn|granian|nginx-granian|granian-redis]" >&2
      exit 1
      ;;
  esac
}

run_one "${SCENARIO}"
