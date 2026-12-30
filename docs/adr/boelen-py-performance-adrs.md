# Boelen Hybrid `@py` Performance & Architecture Decision Records (ADR-01 s.d. ADR-07)

**Repositori:** `https://github.com/nukumalik/boelen`

**Status:** Proposed (Revised post-Audit)

**Tanggal:** 2026-12-30

**Cakupan:** Optimalisasi jalur `@py` (Django, Flask, FastAPI, dan ekosistem PyPI *existing*) pada arsitektur hybrid Boelen tanpa melanggar keamanan produksi, kompatibilitas CPython, maupun prinsip *single source of truth*.

## Ringkasan Keputusan & Posisi Arsitektur

Boelen adalah **compiled runtime/framework bergaya Expo dengan compiler AOT sendiri**:

* **5 crate compiler** (`boelen-frontend`, `boelen-types`, `boelen-ir`, `boelen-codegen-c`, `boelen-jit`) mengompilasi kode **`@native`** secara statis ke C11/native.

* **7 crate runtime & toolchain** (`boelen-cli`, `boelen-manifest`, `boelen-pkg`, `boelen-platform`, `boelen-rt`, `boelen-pybridge`, `boelen-http`) menjalankan server HTTP Rust (`axum`/`hyper` + `tokio`) dan mengelola worker CPython **`@py`** melalui Shared Memory (SHM) + Arrow IPC/DLPack lintas proses.

Untuk aplikasi Python *existing*, peningkatan performa tidak dicapai dengan memaksa framework dinamis di-compile ke C11, melainkan dengan **mengurangi pekerjaan CPython**, **memangkas overhead Rust ↔ Python**, dan **menyediakan jalur migrasi terukur ke `@native`** untuk *hot path* yang terbukti *CPU-bound*.

| ADR | Judul | Tahap | Target | Crate Terdampak | Fokus Utama | 
| ----- | ----- | ----- | ----- | ----- | ----- | 
| **ADR-01** | Adaptive Draining di `MailboxRing` | Tahap 1 | v0.1 | `boelen-platform`, `boelen-pybridge`, `runtime/asgi_host.py` | 0µs overhead saat sepi, batch otomatis, anti *lost wake-up*, non-blocking `asyncio` | 
| **ADR-02** | Stateless Edge Checks & JWT Claims Injection | Tahap 1 | v0.1 | `boelen-http`, `boelen-pybridge`, `runtime/asgi_host.py` | Anti-spoofing header, JWT, *bounded* rate-limit, *streaming* body limit | 
| **ADR-03** | HTTP `Surrogate-Key` Cache & `InvalidationBus` | Tahap 2 | v0.2 | `boelen-http`, `@py` SDK | Caching RFC 9111 + *singleflight* + invalidasi *post-commit* siap multi-node | 
| **ADR-04** | Pre-Fork Worker Pool (`preload_app` + `gc.freeze()`) | Tahap 2 | v0.2 | `boelen-platform`, `runtime/asgi_host.py` | Cek native thread `/proc/self/task`, hemat RAM CoW Linux, fallback `spawn` | 
| **ADR-05** | Explicit `@native` Read Fast-Path & SQL View Contract | Tahap 2 | v0.2 | `boelen-http`, `boelen-codegen-c`, `@py` | *Connection budget*, *trust boundary* parameter JWT vs query | 
| **ADR-06** | `boelen advise` — CPU vs I/O Time Profiling | Tahap 2 | v0.2 | `boelen-http`, `boelen-pybridge`, `boelen-cli` | Proksi `non_cpu_time_us`, rekomendasi `@native` khusus *CPU-bound* | 
| **ADR-07** | Free-Threaded Python (PEP 703) Opt-In Readiness | Tahap 3 | v0.3 | `boelen-platform`, `boelen-pybridge` | Flag eksperimental No-GIL + cek aman versi Python 3.13+ | 

## ADR-01: Adaptive Draining di `MailboxRing`

**Status:** Proposed (Revised) · **Scope:** `boelen-platform`, `boelen-pybridge`, `runtime/asgi_host.py` · **Target:** v0.1

### Konteks & Keputusan

Menghapus jendela tunggu buatan (50–150 µs) yang memperburuk *tail latency* saat trafik sepi serta memperumit pembatalan request (*client disconnect*) dan *backpressure*. Sebagai gantinya, Boelen menerapkan **adaptive draining (opportunistic batching)**: producer (`boelen-http`) langsung menulis ke lock-free ring buffer di SHM dan hanya membangunkan worker jika state atomik menunjukkan worker sedang tidur. Begitu worker bangun, ia menguras seluruh item yang tersedia dalam satu callback tanpa memblokir event loop `asyncio`.

### Kontrak Struct & Trait (`boelen-platform`)

Untuk mencegah *false sharing* antara producer dan consumer, setiap field atomik panas **wajib dipisahkan ke cache line 64-byte sendiri** menggunakan wrapper `CachePadded<T>`.

```
use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::time::Duration;

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerState {
    Sleeping = 0, // Worker menunggu sinyal di event loop / OS notifier
    Running  = 1, // Worker sedang aktif menguras / memproses item
    Pending  = 2, // Ada item baru masuk saat worker masih Running
}

/// Wrapper alignment 64-byte agar setiap atomic berada di cache line terpisah.
#[repr(C, align(64))]
pub struct CachePadded<T>(pub T);

/// Header sinkronisasi lintas proses di awal region SHM.
/// Ukuran total: 4 * 64 byte = 256 byte (tanpa false sharing prod_seq vs cons_seq).
#[repr(C)]
pub struct MailboxWakeHeader {
    pub state: CachePadded<AtomicU32>,    // WorkerState
    pub prod_seq: CachePadded<AtomicU64>, // Hanya ditulis producer
    pub cons_seq: CachePadded<AtomicU64>, // Hanya ditulis consumer
    pub wake_gen: CachePadded<AtomicU32>, // Generasi wake-up
}

pub trait WakeNotifier: Send + Sync {
    /// Membangunkan 1 worker yang sedang tidur. Wajib idempotent & non-blocking.
    fn wake_one(&self, header: &MailboxWakeHeader) -> io::Result<()>;

    /// Mengembalikan raw fd untuk integrasi non-blocking ke asyncio (Linux/macOS).
    #[cfg(unix)]
    fn as_raw_fd(&self) -> std::os::unix::io::RawFd;

    /// Menunggu sinyal wake-up hingga `timeout` (khusus consumer thread non-asyncio).
    fn wait(
        &self,
        header: &MailboxWakeHeader,
        expected_gen: u32,
        timeout: Duration,
    ) -> io::Result<()>;
}

pub trait OsPlatform: Send + Sync {
    type Notifier: WakeNotifier;

    fn create_notifier(&self, shm_name: &str) -> io::Result<Self::Notifier>;
    // ... ShmRegion, WorkerSupervisor, SandboxPolicy
}


```

Implementasi `WakeNotifier` per OS:

* **Linux:** `eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC)` yang didaftarkan langsung ke `asyncio` via `loop.add_reader(fd, on_wake_callback)`.

* **macOS:** `pipe()` non-blocking yang didaftarkan langsung ke `asyncio` via `loop.add_reader(read_fd, on_wake_callback)`; `wake_one` menulis 1 byte (`EAGAIN` dianggap sukses).

* **Windows:** Untuk komunikasi **lintas proses**, gunakan **auto-reset Named Event** (`CreateEventW` + `SetEvent` + `WaitForSingleObject`) yang ditunggu oleh satu **dedicated helper wait thread** ringan lalu meneruskan wake-up ke event loop lewat `loop.call_soon_threadsafe(on_wake_callback)` agar event loop utama tidak pernah terblokir.

### State Machine & Memory Ordering (Anti Lost Wake-Up)

**Perbaikan penting:** Dalam memory model Rust/C++11, `prod_seq.fetch_add(1, Release)` yang diikuti `state.load(SeqCst)` **tidak** menjamin *StoreLoad barrier* (operasi `Release` masih boleh di-reorder setelah `SeqCst` load). Oleh karena itu, wajib menyisipkan **`fence(Ordering::SeqCst)`** tepat di antara update `prod_seq` dan pembacaan `state`.

**Producer (`boelen-http`, setelah payload slot ditulis):**

```
use std::sync::atomic::{fence, Ordering};

// 1. Pastikan slot SHM sudah visible sebelum update prod_seq
header.prod_seq.0.fetch_add(1, Ordering::Release);

// 2. StoreLoad barrier penuh agar write prod_seq pasti terlihat sebelum read state
fence(Ordering::SeqCst);

let prev = header.state.0.load(Ordering::Acquire);
if prev == WorkerState::Sleeping as u32 {
    header.wake_gen.0.fetch_add(1, Ordering::Release);
    if header
        .state
        .0
        .compare_exchange(
            WorkerState::Sleeping as u32,
            WorkerState::Pending as u32,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
        .is_ok()
    {
        notifier.wake_one(header)?;
    }
} else if prev == WorkerState::Running as u32 {
    // Tandai ada kerjaan baru tanpa syscall wake_one
    let _ = header.state.0.compare_exchange(
        WorkerState::Running as u32,
        WorkerState::Pending as u32,
        Ordering::AcqRel,
        Ordering::Relaxed,
    );
}


```

**Consumer Non-Blocking (`runtime/asgi_host.py`):**
Event loop **tidak boleh** memanggil blocking `notifier.wait(..., 250ms)` karena akan membekukan seluruh in-flight coroutine (DB query, outbound HTTP). Sebagai gantinya, gunakan callback non-blocking:

```
MAX_DRAIN_PER_TICK = 64
MAX_CONCURRENCY = 512  # Disesuaikan kapasitas worker
in_flight = 0
drain_scheduled = False

def schedule_drain() -> None:
    global drain_scheduled
    if not drain_scheduled:
        drain_scheduled = True
        loop.call_soon(on_wake_callback)

async def run_request(msg) -> None:
    global in_flight
    try:
        await handle_asgi_request(msg)
    finally:
        was_saturated = (in_flight == MAX_CONCURRENCY)
        in_flight -= 1
        # Wajib jadwalkan ulang saat baru keluar dari kondisi penuh agar state
        # sempat dikembalikan ke SLEEPING (mencegah lost wake-up)
        if was_saturated or not bridge.is_empty():
            schedule_drain()

def on_wake_callback() -> None:
    global in_flight, drain_scheduled
    drain_scheduled = False
    drain_wake_fd(wake_fd)

    drained = 0
    while drained < MAX_DRAIN_PER_TICK and in_flight < MAX_CONCURRENCY:
        bridge.set_state_running()

        while drained < MAX_DRAIN_PER_TICK and in_flight < MAX_CONCURRENCY:
            msg = bridge.try_pop()
            if msg is None:
                break
            in_flight += 1
            drained += 1
            loop.create_task(run_request(msg))

        # Beri kesempatan coroutine yang sudah antre berjalan di event loop
        if drained >= MAX_DRAIN_PER_TICK:
            schedule_drain()
            return

        # Jika kapasitas worker penuh, berhenti pop agar ring buffer penuh
        # dan backpressure 503 di boelen-http aktif secara alami
        if in_flight >= MAX_CONCURRENCY:
            return

        if bridge.load_state_acquire() == STATE_PENDING:
            continue

        if bridge.try_transition_to_sleeping():
            if not bridge.is_empty():
                bridge.set_state_running()
                continue
            break

loop.add_reader(wake_fd, on_wake_callback)

```

### Edge Case & Fallback

* **Event-loop starvation & *backpressure* bocor:** `MAX_DRAIN_PER_TICK` memastikan callback selalu menyerahkan kontrol kembali ke `asyncio` saat trafik padat. Batas `in_flight < MAX_CONCURRENCY` mencegah seluruh ring buffer dipindahkan menjadi ribuan `asyncio.Task` di heap Python, sehingga ring buffer tetap penuh saat worker sibuk dan mekanisme `503 Service Unavailable` di `boelen-http` bekerja nyata.

* **Spurious wake-up:** Callback menguras `wake_fd`, mengecek `bridge.is_empty()`, dan langsung kembali ke event loop dalam hitungan mikrodetik.

* **Ring buffer penuh (*backpressure*):** Producer tidak memblokir thread `tokio`; kembalikan `503 Service Unavailable` + `Retry-After: 1` jika penuh melewati batas tunggu singkat.

* **Worker crash saat `Running`/`Pending`:** `WorkerSupervisor` mereset `header.state` ke `Sleeping` dan membalas request *in-flight* dengan `502 Bad Gateway`.

* **Windows:** Dedicated wait thread pada Named Auto-Reset Event memanggil `loop.call_soon_threadsafe(on_wake_callback)` agar `asyncio` tetap responsif.

## ADR-02: Stateless Edge Checks & JWT Claims Injection

**Status:** Proposed (Revised) · **Scope:** `boelen-http`, `boelen-pybridge`, `runtime/asgi_host.py` · **Target:** v0.1

### Konteks & Keputusan

Menghindari *schema drift* dan inkonsistensi error `422`/`401` yang terjadi bila validasi OpenAPI/bisnis dipaksa pindah ke Rust. Pemeriksaan di `boelen-http` dibatasi hanya pada **stateless edge checks**: *header stripping* anti-spoofing, batas ukuran body berbasis *streaming*, *bounded rate limiting* atomik, dan verifikasi signature/expiry JWT (lalu menginjeksikan claims melalui metadata SHM agar Python tidak decode ulang). Validasi bisnis/skema (Pydantic/DRF) tetap berada di `@py`.

### Skema Header Stripping (Anti-Spoofing)

Middleware paling luar di `boelen-http` wajib menghapus header berikut dari request eksternal **sebelum** routing, rate-limiting, maupun injeksi metadata:

* Semua header berawalan `x-boelen-*` (*case-insensitive*).

* Header eksplisit arah klien → server: `x-forwarded-user`, `x-auth-claims`, `x-surrogate-control`.

* Status verifikasi dikirim **hanya** melalui struct metadata biner di SHM (`EdgeRequestMeta`), bukan lewat header teks HTTP.

### Kontrak Struct (`boelen-http` + `boelen-pybridge`)

```
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtEdgeStatus {
    NoToken = 0,
    Valid   = 1,
    Invalid = 2, // Signature/format salah atau algoritma terlarang (mis. "none")
    Expired = 3,
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct EdgeJwtClaims {
    pub status: JwtEdgeStatus,
    pub _reserved: [u8; 3],
    pub exp: i64,                // Unix timestamp (detik); 0 jika tidak ada
    pub iat: i64,
    pub nbf: i64,
    pub iss_offset: u32,         // Offset ke arena bytes payload SHM
    pub iss_len: u32,
    pub sub_offset: u32,
    pub sub_len: u32,
    pub claims_json_offset: u32, // Claims terverifikasi (raw UTF-8 JSON slice)
    pub claims_json_len: u32,
}

#[repr(C)]
#[derive(Debug, Clone)]
pub struct EdgeRequestMeta {
    pub request_id: u64,
    pub deadline_unix_ms: i64,
    pub client_ip_v6: [u8; 16], // IPv4-mapped IPv6
    pub jwt: EdgeJwtClaims,
    pub body_len: u64,
}


```

Pemetaan di sisi ASGI (`runtime/asgi_host.py`) melalui `scope["extensions"]["boelen.edge"]`:

```
scope["extensions"]["boelen.edge"] = {
    "request_id": meta.request_id,
    "verified_by_edge": meta.jwt.status == 1,
    "jwt": {
        "status": meta.jwt.status,  # "valid" | "invalid" | "expired" | "none"
        "iss": iss_str,
        "sub": sub_str,
        "exp": meta.jwt.exp,
        "claims": parsed_claims_dict,  # Lazy-parsed hanya jika diakses handler
    },
}


```

### Kebijakan Pemeriksaan Edge

1. **Batas ukuran payload (*streaming* untuk `Content-Length` maupun `Transfer-Encoding: chunked`):**

   * `RequestBodyLimitLayer` wajib menghitung jumlah byte aktual **saat chunk dibaca secara streaming**, tidak boleh hanya mengandalkan header `Content-Length` (karena request `Transfer-Encoding: chunked` tidak mengirim `Content-Length`).

   * Default `10 MiB` (bisa di-override per route). Begitu total byte melewati batas, stream langsung diputus dan dibalas `413 Payload Too Large` tanpa meneruskan ke `@py`.

2. **Validasi sintaks JSON (opsional per route):** Hanya aktif bila route opt-in.

3. **Penentuan `client_ip_v6` Aman (`trusted_proxies`):**

   * Tambahkan konfigurasi `trusted_proxies: Vec<IpNet>` (daftar CIDR reverse proxy tepercaya seperti Nginx/Cloudflare/ALB) di manifest `boelen-http`.

   * **Aturan wajib:** hanya baca header `X-Forwarded-For` (**dari kanan ke kiri**, pilih IP pertama yang *bukan* anggota `trusted_proxies`) apabila **TCP peer IP langsung** termasuk dalam `trusted_proxies`. Jika TCP peer IP tidak tepercaya, wajib gunakan TCP peer IP langsung dan abaikan `X-Forwarded-For` agar klien tidak bisa memalsukan IP.

4. **Bounded Rate Limiter (Anti-OOM DDoS):**

   * Gunakan token bucket / GCRA atomik (`compare_exchange_weak` bebas *rollover race*) yang disimpan di dalam **bounded map** (sharded LRU atau *time-wheel* dengan batas keras `max_entries`, mis. `100_000` entri + TTL eviction).

   * Saat kapasitas penuh akibat serangan IP spoofing, lakukan eviction entri paling lama/kedaluwarsa agar penggunaan RAM tetap terukur dan konstan. Saat limit terlampaui, balas `429 Too Many Requests` + `Retry-After`.

5. **Verifikasi JWT ketat:** Allowlist algoritma eksplisit (`RS256`, `ES256`, `EdDSA`, atau `HS256` yang dikonfigurasi); wajib tolak `alg: none` dan *key confusion*; cek `exp` (toleransi *clock skew* default 30 detik), `nbf`, `iss`, dan `aud`.

### Edge Case & Fallback

* **Kebutuhan revocation list / DB check:** Handler `@py` tetap memiliki kewenangan penuh menolak token walaupun `verified_by_edge == True`.

* **Token kadaluarsa saat antre di SHM:** Handler `@py` memeriksa `exp < now()` sebelum memproses aksi sensitif.

* **Format error kustom (401/422):** Mode **`Passthrough`** per route meneruskan status `Invalid`/`Expired` ke `@py`.

* **Rotasi key / JWKS gagal:** Cache JWKS dengan TTL + *negative cache*; jika `kid` baru gagal di-refresh, *fail-closed* (`401`) untuk route strict atau *passthrough* untuk route kompatibilitas.

## ADR-03: HTTP `Surrogate-Key` Cache & `InvalidationBus`

**Status:** Proposed (Revised) · **Scope:** `boelen-http`, `@py` SDK · **Target:** v0.2

### Konteks & Keputusan

Menggunakan **HTTP-standard caching (RFC 9111: `ETag`, `Cache-Control`, `Vary`)** ditambah tag **`Surrogate-Key`** (pola Varnish/Fastly) dan **`singleflight` request coalescing** untuk mencegah *cache stampede*. Sinyal invalidasi **wajib** dikirim pasca-*commit* transaksi database lewat trait `InvalidationBus` yang agnostik terhadap backend (SHM untuk single-node, siap di-swap ke Redis Pub/Sub atau Postgres `LISTEN/NOTIFY`).

### Kontrak Trait & Struct (`boelen-http`)

```
use async_trait::async_trait;
use futures_core::stream::BoxStream;

#[derive(Debug, Clone)]
pub struct CacheMemoryConfig {
    /// Batas keras total memori cache (eviction TinyLFU / LRU)
    pub max_cache_bytes: usize, // Default: 256 MiB
    /// Batas ukuran 1 respons yang boleh masuk cache; lebih besar otomatis bypass
    pub max_entry_bytes: usize, // Default: 1 MiB
}

#[derive(Debug, Clone)]
pub struct InvalidationEvent {
    pub epoch: u64,
    pub keys: Vec<String>,   // Maksimal 32 key per event untuk mencegah amplification
    pub origin_node: String, // Mencegah loop pada Pub/Sub multi-node
}

#[async_trait]
pub trait InvalidationBus: Send + Sync {
    async fn publish(&self, event: InvalidationEvent) -> Result<(), InvalidationError>;
    async fn subscribe(&self) -> Result<BoxStream<'static, InvalidationEvent>, InvalidationError>;
}


```

Adapter yang didukung:

* **`ShmInvalidationBus` (v0.1 default):** Ring buffer lock-free khusus invalidasi di SHM dari `@py` ke `boelen-http`.

* **`RedisInvalidationBus` / `PgNotifyInvalidationBus` (future adapter):** Untuk deployment multi-node (2+ instance).

### Aturan Penanganan Header HTTP di `boelen-http` (RFC 9111 Compliant)

* **Cache key:** `method + scheme + host + path_and_query + hash(normalized_vary_headers)`. Hanya cache `GET` dan `HEAD` dengan status `200`, `203`, `204`, `301`, atau `410`.

* **Bypass Data Privat (WAJIB):** Jika request membawa header **`Authorization`** atau **`Cookie`**, **wajib bypass cache** kecuali respons secara eksplisit mengirim **`Cache-Control: public`**. Ini mencegah respons privat (mis. `GET /me`) milik User A disajikan ke User B.

* **`Vary` & `Set-Cookie`:** Normalisasi whitelist header (default `Accept-Encoding`, `Accept-Language`). Jika respons mengandung **`Vary: *`** atau **`Set-Cookie`**, **jangan cache**.

* **`ETag` & Conditional GET:** Simpan `ETag` dari `@py`. Jika request membawa `If-None-Match` yang cocok dan entri masih *fresh*, balas `304 Not Modified` dari Rust tanpa membangunkan `@py`.

* **`Surrogate-Key`:** Parse daftar key dipisahkan spasi (maks. 32 key per respons, maks. 64 karakter per key). **Strip header `Surrogate-Key` sebelum respons dikirim ke klien publik**.

* **Anti Cache Stampede (`singleflight`):** Ketika cache miss terjadi untuk sebuah cache key populer (mis. setelah invalidasi `orders:list`), `boelen-http` hanya mengirim **1 request** ke `@py` sementara request identik lainnya yang masuk bersamaan menunggu hasil dari request pemimpin tersebut (dengan timeout guard).

### Integrasi Post-Commit Hook di Sisi `@py`

**Django (`transaction.on_commit`):**

```
from django.db import transaction
from boelen.cache import invalidate_keys

def update_order(order_id: int, product_id: int, data: dict):
    with transaction.atomic():
        Order.objects.filter(id=order_id).update(**data)
        # Wajib post-commit agar tidak terjadi race condition / stale read
        transaction.on_commit(
            lambda: invalidate_keys([f"order:{order_id}", f"product:{product_id}"])
        )


```

**FastAPI (eksplisit pasca-commit — hindari LIFO teardown dependency!):**
Karena teardown dependency `yield` di FastAPI berjalan **LIFO**, sebuah dependency yang bergantung pada `get_db` akan menjalankan teardown *sebelum* `get_db` melakukan `commit()`. Gunakan salah satu dari dua pola aman ini:

```
# Opsi A: Panggil eksplisit setelah await db.commit() di service/handler
@app.put("/orders/{order_id}")
async def update_order(order_id: int, payload: OrderUpdate, db=Depends(get_db)):
    order = await apply_order_update(db, order_id, payload)
    await db.commit()
    await invalidate_keys([f"order:{order_id}", f"product:{order.product_id}"])
    return order

# Opsi B: SQLAlchemy event listener (after_commit)
from sqlalchemy import event
from sqlalchemy.orm import Session

@event.listens_for(Session, "after_commit")
def on_after_commit(session):
    keys = session.info.pop("boelen_invalidate_keys", None)
    if keys:
        invalidate_keys_sync(keys)


```

### Edge Case & Fallback

* **High-cardinality query / respons raksasa (Anti-OOM):** Terapkan batas keras `max_cache_bytes` (dengan eviction **TinyLFU/LRU**) dan `max_entry_bytes` (default `1 MiB`; respons lebih besar otomatis bypass cache). Ini mencegah serangan seperti `?utm_source=1..1000000` atau file puluhan MB menghabiskan RAM `boelen-http`.

* **SHM Invalidation Ring penuh:** **Jangan drop diam-diam**. Naikkan `global_cache_epoch` secara atomik untuk menandai seluruh cache *stale* dan catat warning.

* **Singleflight leader gagal/timeout:** Propagasikan error atau bangunkan waiter dengan jitter singkat agar tidak terjadi *thundering herd*.

* **Rollback transaksi DB:** Tidak memicu invalidasi karena eksekusi terjadi setelah commit sukses.

* **Multi-node tanpa adapter bersama:** `boelen doctor` menampilkan peringatan bila >1 node memakai `ShmInvalidationBus`.

## ADR-04: Pre-Fork Worker Pool (`preload_app` + `gc.freeze()`)

**Status:** Proposed (Revised) · **Scope:** `boelen-platform`, `runtime/asgi_host.py` · **Target:** v0.2

### Konteks & Keputusan

Menghindari deadlock dan korupsi koneksi akibat `fork()` pasca-import saat ada background thread (baik thread Python maupun OS native thread dari C/C++/Rust extension). Boelen menerapkan **`preload_app` + `gc.freeze()` + `post_fork` hook** khusus di **Linux**, serta otomatis fallback ke **`spawn`** di **macOS** dan **Windows**.

### Kontrak Struct & Trait (`boelen-platform`)

```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerLaunchMode {
    PreFork, // Linux only, wajib OS thread count == 1 sebelum fork
    Spawn,   // Default aman untuk macOS, Windows, atau app dengan background thread
}

#[derive(Debug, Clone)]
pub struct WorkerPoolConfig {
    pub mode: WorkerLaunchMode,
    pub num_workers: usize,
    pub max_requests_per_worker: Option<u64>, // Mitigasi degradasi CoW / memory leak
    pub pre_fork_module: String,
    pub post_fork_hook: Option<String>,       // "app.hooks:on_post_fork"
}

pub trait WorkerLauncher: Send + Sync {
    fn select_mode(&self, requested: WorkerLaunchMode) -> WorkerLaunchMode;
    fn start_pool(&self, cfg: &WorkerPoolConfig) -> std::io::Result<Vec<WorkerHandle>>;
}


```

### Alur Startup `PreFork` di Sisi Python (`runtime/asgi_host.py`)

1. **Tahap Preload & Cek OS Thread Count (Linux):** Import `cfg.pre_fork_module`, muat route/schema, lalu **wajib verifikasi jumlah OS pthread** (bukan hanya `threading.active_count()`, karena library native seperti gRPC C-core, OpenBLAS, OpenTelemetry, dan driver DB membuat pthread yang tidak terlihat Python):

   ```
   import os
   
   def os_thread_count() -> int:
       try:
           return len(os.listdir("/proc/self/task"))
       except FileNotFoundError:
           with open("/proc/self/status", "r", encoding="utf-8") as f:
               for line in f:
                   if line.startswith("Threads:"):
                       return int(line.split()[1])
           return 0
   
   if os_thread_count() != 1:
       sys.exit(EXIT_CODE_FALLBACK_SPAWN)
   
   
   ```

2. **Freeze Heap untuk Copy-on-Write (CoW):**

   ```
   import gc
   gc.collect()
   gc.freeze()
   
   
   ```

3. **`fork()` N worker.**

4. **Tahap `post_fork` (per worker):** Re-seed RNG (`random.seed()`), buka DB pool / Redis / `asyncio` event loop baru, jalankan `cfg.post_fork_hook`, dan hubungkan ke slot SHM `MailboxRing` masing-masing.

### Edge Case & Fallback

* **OS thread > 1 terdeteksi saat preload:** Worker keluar dengan `EXIT_CODE_FALLBACK_SPAWN`; `WorkerSupervisor` otomatis me-restart pool dalam mode `Spawn` dan mencatat peringatan di `boelen doctor`.

* **Degradasi CoW seiring waktu:** Aktifkan `max_requests_per_worker` (mis. `10_000` + jitter acak 10%).

* **Crash di `post_fork_hook`:** Terapkan *exponential backoff* (maks. 5 kali berturut-turut) sebelum menandai pool `Unhealthy`.

## ADR-05: Explicit `@native` Read Fast-Path & SQL View Contract

**Status:** Proposed (Revised) · **Scope:** `boelen-http`, `boelen-codegen-c`, `@py` · **Target:** v0.2

### Konteks & Keputusan

**Melarang *magic bypass* ORM** guna mencegah *dual source of truth*. Jalur baca cepat tanpa ORM wajib dinyatakan eksplisit sebagai route `@native` atau streaming JSON dari SQL View yang dikelola oleh migrasi database Python yang sama—lengkap dengan **trust boundary parameter yang tegas** dan **perencanaan *connection budget*** agar `max_connections` Postgres tidak habis.

### Kontrak Struct (`boelen-http`)

```
#[derive(Debug, Clone)]
pub enum ParamBinding {
    /// Diambil eksklusif dari EdgeJwtClaims terverifikasi (TIDAK boleh dari query/path klien)
    TrustedJwtClaim { column: String, claim_name: String },
    /// Diambil dari parameter path HTTP yang sudah lolos tipe dasar
    PathParam { column: String, name: String },
    /// Diambil dari query string HTTP (khusus filter non-keamanan)
    QueryParam { column: String, name: String },
}

#[derive(Debug, Clone)]
pub enum FastPathSource {
    NativeHandler { symbol: String },
    SqlJsonView {
        view_name: String,              // Wajib lolos allowlist identifier [a-zA-Z0-9_.]
        bindings: Vec<ParamBinding>,    // Memisahkan trusted claim vs user input
        max_rows: u32,
        pool_name: String,
    },
}

#[derive(Debug, Clone)]
pub struct ConnectionBudgetConfig {
    pub db_max_connections: u32,  // Contoh: 100
    pub rust_pool_max: u32,       // Contoh: 20 (untuk seluruh SqlJsonView)
    pub py_worker_pool_max: u32,  // Per worker; validasi: rust + (py * workers) <= db_max
}

#[derive(Debug, Clone)]
pub struct FastPathRoute {
    pub path: String,                         // Hanya GET / HEAD
    pub source: FastPathSource,
    pub requires_valid_jwt: bool,
    pub surrogate_key_template: Option<String>,
}


```

### Alur Eksekusi & Guard Keamanan `SqlJsonView`

1. **Connection budget check saat startup:** `boelen-http` memvalidasi `rust_pool_max + (py_worker_pool_max * num_workers) <= db_max_connections` dan menampilkan warning/error jika melebihi anggaran (atau menyarankan PgBouncer).

2. **Trust boundary parameter:** Parameter seperti `tenant_id` atau `user_id` **wajib** memakai `ParamBinding::TrustedJwtClaim`. Jika klien mengirim `?tenant_id=korban`, nilai query string tersebut diabaikan sepenuhnya oleh prepared statement.

3. **Allowlist view & fail-fast:** `view_name` hanya berasal dari manifest startup; validasi keberadaan view dan kolom `payload_json` saat boot.

4. **Stream langsung:** Jalankan `SELECT payload_json FROM <view_name> ... LIMIT $N` dan stream byte JSON langsung ke respons HTTP.

### Edge Case & Fallback

* **Migrasi belum dijalankan / view tidak cocok:** *Fail fast* saat startup.

* **Logika authorization kompleks non-SQL:** Arahkan ke `@py` (dipercepat cache ADR-03 bila read-heavy).

## ADR-06: `boelen advise` — CPU vs I/O Time Profiling

**Status:** Proposed (Revised) · **Scope:** `boelen-http`, `boelen-pybridge`, `boelen-cli` · **Target:** v0.2

### Konteks & Keputusan

Mengukur *waktu I/O spesifik* (query DB + HTTP eksternal) secara akurat menuntut *monkey-patch* berat ke semua driver Python. Oleh karena itu, Boelen memakai proksi yang jujur, ringan, dan bebas *instrumentation*: **`non_cpu_time_us = wall_time_us.saturating_sub(py_cpu_time_us)`** sebagai gabungan I/O wait dan waktu antre di event loop.

### Kontrak Struct Telemetri (`boelen-pybridge`)

```
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteTimingSample {
    pub route_id: u32,
    pub wall_time_us: u64,    // Total waktu request (HTTP + worker)
    pub py_cpu_time_us: u64,  // Delta thread_time_ns() / process_time_ns()
    pub non_cpu_time_us: u64, // wall_time_us.saturating_sub(py_cpu_time_us)
    pub resp_bytes: u64,
    pub status_code: u16,
    pub approximate_cpu: u8,  // 1 jika asyncio concurrency > 1 saat request berjalan
    pub _pad: [u8; 5],
}


```

Aturan klasifikasi (`cpu_ratio = p95(py_cpu_time_us) / max(p95(wall_time_us), 1)`):

* **`CPU_BOUND` (`cpu_ratio >= 0.60` dan `p95(wall_time_us) >= 10ms` atau high-RPS):** Sarankan migrasi ke **`@native`**.

* **`IO_OR_WAIT_BOUND` (`cpu_ratio < 0.30` dan `non_cpu_time_us` dominan):** Jangan sarankan `@native`; tampilkan peringatan *bottleneck* DB/network/event-loop dan sarankan optimasi query atau cache `Surrogate-Key` (ADR-03).

* **`MIXED` (`0.30 <= cpu_ratio < 0.60`):** Sarankan evaluasi serialisasi JSON atau validasi payload besar.

### Edge Case & Fallback

* **Konkurensi `asyncio` dalam satu thread:** Jika `approximate_cpu == 1`, output CLI mencantumkan catatan bahwa angka CPU bersifat aproksimasi.

* **Overhead produksi:** Sampling probabilistik default 1%–5% (100% hanya saat `boelen advise --record`).

* **Route jarang dipanggil:** Abaikan route dengan sampel `< 100` request.

## ADR-07: Free-Threaded Python (PEP 703 / No-GIL) Opt-In Readiness

**Status:** Proposed (Revised) · **Scope:** `boelen-platform`, `boelen-pybridge` · **Target:** v0.3 (Experimental)

### Konteks & Keputusan

Karena `boelen-pybridge` tidak di-link dengan PyO3, satu binary Boelen bisa menjalankan worker pada CPython *free-threaded* (no-GIL). Namun karena satu C-extension lama dapat mengaktifkan kembali GIL saat runtime, fitur ini ditetapkan sebagai **flag eksperimental *opt-in*** dengan pengecekan kompatibel lintas versi Python (3.11–3.15).

### Kontrak Konfigurasi (`boelen-platform`)

```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyRuntimeMode {
    MultiProcess,      // Default produksi (aman untuk semua C-extension)
    FreeThreadedOptIn, // Eksperimental: 1 proses dengan N worker thread (PEP 703)
}

#[derive(Debug, Clone)]
pub struct PyRuntimeCapability {
    pub version_major: u8,
    pub version_minor: u8,
    pub gil_enabled_at_runtime: bool,
    pub mode_active: PyRuntimeMode,
}


```

Pengecekan aman lintas versi di `runtime/asgi_host.py` (karena `sys._is_gil_enabled()` baru tersedia mulai Python 3.13+):

```
import sys

gil_enabled = getattr(sys, "_is_gil_enabled", lambda: True)()


```

Persyaratan arsitektur sejak `v0.1`:

1. **`MailboxRing` (ADR-01)** dirancang lock-free dan *thread-safe* lintas thread maupun lintas proses.

2. **`asgi_host.py`** bebas dari state request global; gunakan `contextvars` atau state lokal coroutine.

3. Jika `FreeThreadedOptIn` aktif dan `gil_enabled` bernilai `True` setelah semua import selesai, tampilkan peringatan keras di log & `boelen doctor`, serta sediakan fallback otomatis ke `MultiProcess`.

### Edge Case & Fallback

* **Python 3.11 / 3.12 atau build standar (non-`t`):** `getattr(sys, "_is_gil_enabled", lambda: True)()` mengembalikan `True` dengan aman tanpa `AttributeError`, lalu fallback ke `MultiProcess` disertai path binary Python yang terdeteksi.

* **Library web tidak *thread-safe*:** Wajibkan *concurrency stress test* sebelum memakai mode eksperimental di produksi.

## Roadmap & Checklist Implementasi per Crate

### Tahap 1 — Fondasi v0.1 (Prioritas Wajib Sebelum Coding)

* \[ \] **ADR-01 (`boelen-platform`):** Implementasi `CachePadded<T>`, `WorkerState`, `MailboxWakeHeader` (tanpa false sharing), dan trait `WakeNotifier`.

* \[ \] **ADR-01 (`boelen-platform`):** Implementasi `EventFdNotifier` (Linux), `PipeKqueueNotifier` (macOS), dan `NamedEventNotifier` + helper wait thread (Windows).

* \[ \] **ADR-01 (`boelen-pybridge`):** Pasang `fence(Ordering::SeqCst)` di producer sebelum `state.load(Acquire)` dan double-check `SeqCst` di consumer.

* \[ \] **ADR-01 (`runtime/asgi_host.py`):** Integrasikan `wake_fd` non-blocking via `loop.add_reader` dengan batas `MAX_DRAIN_PER_TICK` (anti starvation) dan `in_flight < MAX_CONCURRENCY` (menjaga backpressure `503`).

* \[ \] **ADR-01 (Test):** Stress test MPMC ≥ 100.000 pesan tanpa *lost wake-up*, uji *backpressure* `503`, dan uji *non-blocking* coroutine saat worker idle.

* \[ \] **ADR-02 (`boelen-http`):** Middleware *strip* header `x-boelen-*`, `x-forwarded-user`, `x-auth-claims`, `x-surrogate-control`.

* \[ \] **ADR-02 (`boelen-http`):** `RequestBodyLimitLayer` *streaming* (menangani `Transfer-Encoding: chunked`) → `413`.

* \[ \] **ADR-02 (`boelen-http`):** Konfigurasi `trusted_proxies: Vec<IpNet>` (parsing `X-Forwarded-For` kanan→kiri) + rate limiter atomik **bounded map / LRU eviction + TTL** → `429` + `Retry-After`.

* \[ \] **ADR-02 (`boelen-http`):** Verifier JWT ketat (allowlist `alg`, tolak `none`, cek `exp`/`nbf`/`iss`/`aud`, mode `Passthrough`).

* \[ \] **ADR-02 (`boelen-pybridge` + `asgi_host.py`):** Injeksi `EdgeRequestMeta` / `EdgeJwtClaims` ke `scope["extensions"]["boelen.edge"]`.

### Tahap 2 — Skala & Penghematan Beban v0.2

* \[ \] **ADR-03 (`boelen-http`):** Trait `InvalidationBus` + `ShmInvalidationBus` (fallback `global_cache_epoch`).

* \[ \] **ADR-03 (`boelen-http`):** Cache RFC 9111 dengan batas memori `max_cache_bytes` (TinyLFU/LRU) & `max_entry_bytes` (1 MiB), bypass **`Authorization`/`Cookie`** tanpa `Cache-Control: public`, bypass `Vary: *`/`Set-Cookie`, `ETag`/`304`, strip `Surrogate-Key`, dan **`singleflight` coalescing**.

* \[ \] **ADR-03 (`@py` SDK):** Helper `boelen.cache.invalidate_keys()` + dokumentasi Django `transaction.on_commit()` dan FastAPI post-`commit()` / SQLAlchemy `after_commit`.

* \[ \] **ADR-04 (`boelen-platform` + `asgi_host.py`):** `WorkerLaunchMode` (`PreFork` / `Spawn`), cek OS thread `/proc/self/task` (fallback `spawn` bila >1 atau non-Linux), `gc.freeze()`, `post_fork_hook`, dan `max_requests_per_worker`.

* \[ \] **ADR-05 (`boelen-http`):** Kontrak `FastPathRoute`, `ParamBinding` (`TrustedJwtClaim` vs `PathParam`/`QueryParam`), `ConnectionBudgetConfig`, dan validasi *fail-fast* saat startup.

* \[ \] **ADR-06 (`boelen-pybridge` + `boelen-cli`):** Sampling `RouteTimingSample` (1%–5%, memakai `non_cpu_time_us`) dan subcommand `boelen advise`.

### Tahap 3 — Eksperimental v0.3

* \[ \] **ADR-07 (`boelen-platform` + `boelen-pybridge`):** Audit bebas global mutable state di `asgi_host.py`, flag `PyRuntimeMode::FreeThreadedOptIn`, dan cek `getattr(sys, "_is_gil_enabled", lambda: True)()`.

## Rencana Uji Benchmark Jujur (Validasi Tahap 1)

Bandingkan **Boelen `@py`** vs **Uvicorn** vs **Granian** pada hardware dan dataset identik untuk empat skenario:

1. **Ping JSON kecil (konkurensi 1, 50, 200):** Ukur p50/p95/p99 latency untuk memastikan *adaptive draining* non-blocking tidak menambah latency saat sepi dan meningkatkan RPS saat padat.

2. **Endpoint terproteksi JWT (20% token invalid/expired, 80% valid):** Ukur penurunan utilisasi CPU worker Python setelah edge verification di Rust aktif.

3. **Upload `Transfer-Encoding: chunked` > batas (`413`) & DDoS IP spoofing (`429`):** Verifikasi **0 request** masuk ke `asgi_host.py` dan memori rate limiter tetap *bounded*.

4. **Coroutine paralel saat worker baru idle:** Verifikasi `loop.add_reader` tidak membekukan request DB/HTTP lain yang sedang berjalan.