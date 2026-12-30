# Boelen Benchmark Specification (`benches/`)

**Repositori:** `https://github.com/nukumalik/boelen`

**Status:** Proposed (Revised post-Audit)

**Tanggal:** 2026-12-30

**Dokumen Pendamping:**

* `boelen-py-performance-adrs.md` (ADR-01 s.d. ADR-07)

* `boelen-progressive-native-adoption.md` (Adopsi Progresif `@native` & Edge Middleware Parity)

**Tujuan:** Menyediakan spesifikasi harness benchmark yang **jujur, *apples-to-apples*, dan *reproducible*** untuk menguji klaim performa Boelen melawan kompetitor produksi nyata (Uvicorn, Granian, Nginx/Caddy + Granian, mypyc, Cython, dan PyO3)—tanpa trik *marketing* atau angka fiktif.

## 1. Metodologi Wajib & Aturan Fair-Play

Seluruh hasil yang dipublikasikan **wajib** memenuhi aturan berikut agar tahan terhadap audit komunitas *systems* dan backend:

### A. Anti *Coordinated Omission* (Open-Loop Load Generator)

* **Dilarang** memakai *closed-loop generator* standar (`ab`, `wrk` biasa) sebagai sumber angka *tail latency* (`p99`/`p99.9`).

* **Wajib** memakai *open-loop load generator*:

  * `wrk2` (`-R <target_rps> -c <conns> -d <duration>`)

  * `oha` dengan rate konstan (`-q <target_rps>`)

  * `k6` dengan executor `constant-arrival-rate`

* **Siklus uji standar per skenario:**

  1. **Warm-up:** minimal 15 detik (dibuang dari hasil akhir).

  2. **Measurement:** minimal 60 detik per level beban.

  3. **Repetisi:** minimal 3 run terpisah; laporkan **median** dan rentang **min–max / IQR**.

### B. CPU Pinning & Resource Budget Setara

* Load generator dan *System Under Test* (SUT) **wajib dipisahkan core CPU-nya** (atau dijalankan di host berbeda pada jaringan lokal rendah jitter).

* Semua SUT diuji di bawah **anggaran CPU & RAM identik** (contoh standar: **`4 vCPU`**, **`4 GiB RAM`** via `taskset` atau Docker **`--cpuset-cpus="0-3" --memory=4g`** untuk SUT dan core terpisah **`--cpuset-cpus="4-7"`** untuk load generator). Hindari `--cpus=4` di Docker karena Linux CFS bandwidth throttling (`cpu.cfs_quota_us`) dapat memicu jeda puluhan milidetik yang mengotori angka `p99`/`p99.9`.

* Pembagian thread/worker wajib dicatat secara transparan:

| Sistem | Total Kuota CPU | Alokasi Worker / Runtime | 
| ----- | ----- | ----- | 
| **Boelen `@py` (Hybrid)** | 4 vCPU | 2 Tokio worker thread (Rust) + 2 `@py` worker process | 
| **Granian (standalone)** | 4 vCPU | 4 ASGI worker process | 
| **Uvicorn (+uvloop)** | 4 vCPU | 4 ASGI worker process | 
| **Nginx / Caddy + Granian** | 4 vCPU | 1 core Nginx/Caddy + 3 core Granian worker | 
| **Redis + Granian** *(referensi multi-node)* | 4 vCPU SUT + 1 vCPU Redis (tercatat eksplisit) | 4 Granian worker + 1 instance Redis lokal | 

### C. Pemisahan dari CI Rutin & Metadata Wajib

* Benchmark dijalankan di **workflow/mesin khusus yang terpisah dari CI rutin** (menghindari gangguan *noisy neighbor*).

* Setiap eksekusi wajib menghasilkan `results/<scenario>/<timestamp>.json` yang menyimpan metadata lingkungan lengkap:

  * Commit SHA Boelen, versi exact Python, Rust, Uvicorn, Granian, Nginx/Caddy, Cython/mypyc/PyO3, dan Redis.

  * Spesifikasi hardware: model CPU, jumlah core, RAM, kernel/OS, dan mode CPU governor (`performance`).

  * Perintah eksekusi persis (*exact CLI command*) untuk reproduksi 1-baris.

## 2. Lima Skenario Benchmark

### Skenario 1 — Baseline Kejujuran: 100% `@py` ("Hello JSON", Tanpa Cache)

* **Tujuan:** **Budgeting overhead** `boelen-pybridge` (ADR-01 *adaptive draining*). Tidak dimaksudkan untuk pura-pura mengalahkan Granian *in-process* (PyO3), melainkan memverifikasi **0 µs *idle penalty*** pada beban rendah dan biaya SHM lintas proses yang tetap tipis.

* **Kompetitor:** Uvicorn (+uvloop), Granian, **Boelen `@py`** (tanpa cache).

* **Titik uji:**

  * Open-loop arrival rate rendah (konkurensi efektif 1) → membuktikan tidak ada timer tunggu buatan.

  * Arrival rate menengah & tinggi hingga titik saturasi.

* **Metrik wajib:** RPS stabil maksimum (sebelum `p99` melampaui 50 ms), `p50`/`p95`/`p99`, RSS RAM total, dan pemakaian CPU.

### Skenario 2 — Arena Utama: Mixed Workload & Kurva Hukum Amdahl (Strangler-Fig)

* **Tujuan:** Membuktikan dampak nyata migrasi bertahap *hot path* dari `@py` ke route `@native` tanpa menulis ulang seluruh aplikasi Python.

* **Aturan Pareto / Hukum Amdahl:** Proporsi **diukur berdasarkan volume trafik**, *bukan* jumlah route.

  * Jalankan kurva pada **4 titik proporsi trafik `@native`**: **`0%` → `20%` → `50%` → `80%`**.

  * Sisa trafik (`100%` → `80%` → `50%` → `20%`) tetap masuk ke endpoint `@py`.

* **Kompetitor:** Uvicorn (+uvloop), Granian (100% FastAPI), **Boelen Hybrid** (pada 0%, 20%, 50%, 80% trafik `@native`).

* **Metrik wajib:** Kurva total RPS terhadap % trafik `@native`, `p99` terpisah untuk endpoint `@py` vs `@native`, serta penurunan RSS RAM saat worker `@py` tidak lagi terbebani *hot path*.

### Skenario 3 — Edge Defense: Trafik Normal + Abuse (ADR-02)

* **Tujuan:** Mengukur efektivitas *stateless edge checks* (JWT, rate-limit `429`, *streaming* chunked body limit `413`) di bawah serangan tanpa mengorbankan user valid.

* **Komposisi trafik:**

  * `70%` request valid (token sah, ukuran body normal).

  * `15%` JWT invalid / expired / `alg: none`.

  * `10%` burst melewati batas rate limit (`429`).

  * `5%` upload `Transfer-Encoding: chunked` melebihi batas (`413`).

* **Kompetitor (*apples-to-apples* produksi):**

  * **Nginx OSS / Caddy + Granian** (`nginx_edge.conf` menangani rate-limit `limit_req` dan body-limit `client_max_body_size`, sedangkan validasi JWT tetap di Granian/Python karena Nginx OSS bawaan tidak memiliki modul JWT—fitur itu butuh Nginx Plus, OpenResty/Lua, atau plugin tambahan). Jika ingin membandingkan JWT di edge eksternal, sebutkan eksplisit varian OpenResty/Caddy plugin.

  * **Uvicorn / Granian standalone** (hanya sebagai referensi *baseline*).

  * **Boelen `@py`** (semua edge check di `boelen-http`).

* **Metrik wajib:** `p99` latency **khusus untuk 70% user valid**, utilisasi CPU worker Python, **jumlah request invalid/`413`/`429` yang masuk ke `asgi_host.py`** (target Boelen: **`0`**), serta kestabilan memori rate limiter saat uji IP spoofing (*bounded map*).

* **Nilai banding kunci:** Perlihatkan apakah Boelen menyamai/mengalahkan **Nginx + Granian** dengan **1 *network hop* lebih sedikit** dan hanya **1 proses/service operasional**.

### Skenario 4 — Read-Heavy API & Cache Stampede (ADR-03)

* **Tujuan:** Menguji efisiensi HTTP `Surrogate-Key` cache, *post-commit invalidation*, dan `singleflight` coalescing saat terjadi *cache stampede*.

* **Pola beban:** `95%` `GET` pada dataset kecil/menengah, `5%` `POST`/`PUT` yang melakukan commit transaksi lalu memicu invalidasi tag populer tepat saat ratusan request `GET` datang bersamaan.

* **Kompetitor (*apples-to-apples*):**

  * **Nginx (`proxy_cache_lock on`) + Granian** — sama-sama *single-node edge coalescing*.

  * **Granian + Redis cache** — referensi *multi-node* (wajib beri catatan eksplisit bahwa Redis membayar biaya TCP/loopback RTT dan serialisasi karena didesain untuk skala multi-node, sedangkan `ShmInvalidationBus` Boelen bersifat *single-node*).

  * **Boelen `@py`** (`Surrogate-Key` + `singleflight` + `ShmInvalidationBus`).

* **Metrik wajib:** Jumlah *cache miss* yang benar-benar menghantam worker/DB saat invalidasi serentak, `p99` pada saat burst stampede, dan **jumlah *stale read* pasca-commit** (target: **`0`**).

### Skenario 5 — Komputasi Murni *In-Process* (Buffer Protocol & GIL Release)

* **Tujuan:** Menguji efisiensi `@native(in_process=True, release_gil=True)` (`.so`/`.dll` C11) secara jujur melawan solusi akselerasi Python yang sudah mapan.

* **Framing kemenangan jujur:** Target Boelen di skenario ini **bukan** mengalahkan kecepatan mentah Cython/PyO3 pada `array('d')`, melainkan mencapai **paritas performa dalam rentang `±5%–10%` terhadap Cython/PyO3** *tanpa menulis Rust/C dan tanpa build system terpisah*.

* **Kompetitor:** Pure Python, **mypyc**, **Cython**, **PyO3 + maturin**, **Boelen `@native(in_process=True)`**.

* **Dua variasi input (wajib dipublikasikan keduanya):**

  1. `array('d')` / `memoryview` (*zero-copy* Buffer Protocol).

  2. `list[float]` (*copy-with-validation* $O(N)$ — menunjukkan biaya marshaling secara transparan).

* **Dua mode uji:**

  1. *Single-threaded* compute microbenchmark (ns/call).

  2. *Concurrent async FastAPI* (`asyncio.to_thread` untuk fungsi komputasi berat + request `/ping` ringan secara paralel) untuk memverifikasi `Py_BEGIN_ALLOW_THREADS` (`release_gil=True`) menjaga `p99` `/ping` tetap datar.

## 3. Struktur Direktori `benches/` yang Disarankan

```
benches/
├── README.md                  # Panduan reproduksi 1-command & aturan fair-play
├── run_all.sh                 # Orkestrator CPU pinning, warm-up, 3x run, output JSON
├── docker-compose.yml         # Definisi kuota CPU/RAM setara (4 vCPU, 4 GiB)
├── fixtures/
│   ├── app_fastapi.py         # App identik untuk Uvicorn, Granian, & Boelen @py
│   ├── app_boelen_hybrid/     # Endpoint @native untuk kurva 0%->20%->50%->80%
│   ├── nginx_edge.conf        # Konfigurasi Nginx + Granian & proxy_cache_lock
│   └── compute_kernels/       # Pure Py, mypyc, Cython, PyO3, & Boelen @native
├── workloads/
│   ├── s1_baseline.lua        # wrk2 / k6 script
│   ├── s2_mixed_amdahl.js     # Parameterized NATIVE_TRAFFIC_RATIO
│   ├── s3_edge_defense.js     # 70/15/10/5 traffic mix + chunked + IP spoof
│   ├── s4_stampede.js         # 95/5 read/write + post-commit invalidation burst
│   └── s5_compute_async.js    # Parallel compute + /ping tail latency
└── results/
    └── .gitkeep               # Hanya menyimpan artefak hasil nyata & metadata JSON

```

## 4. Checklist Sebelum Memublikasikan Hasil

* \[ \] Seluruh angka berasal dari eksekusi nyata harness (tidak ada angka estimasi atau placeholder).

* \[ \] Semua skenario dijalankan dengan *open-loop* generator (`wrk2` / `oha -q` / `k6 constant-arrival-rate`) dan CPU pinning aktif.

* \[ \] Total anggaran CPU (mis. 4 vCPU) setara di seluruh peserta dan tercatat di tabel konfigurasi.

* \[ \] Skenario 3 & 4 menyertakan **Nginx/Caddy + Granian** sebagai pembanding produksi.

* \[ \] Skenario 2 menampilkan kurva penuh **`0% → 20% → 50% → 80%` trafik `@native`** (bukan hanya 1 titik).

* \[ \] Skenario 5 menampilkan perbandingan `list[float]` vs `array('d')` secara transparan beserta catatan paritas vs Cython/PyO3.

* \[ \] Kelemahan / area kalah Boelen (mis. overhead IPC Skenario 1 atau batas single-node `ShmInvalidationBus`) ditampilkan apa adanya di laporan akhir.