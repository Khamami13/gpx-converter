# GPX to KMZ, KML & Excel Converter

Free online tool: drop a `.gpx` file (Garmin Oregon/eTrex/GPSMAP, BaseCamp,
phone apps) and download it as **KMZ**, **KML**, or **Excel (.xlsx)**.
Conversion is compiled from Rust to WebAssembly and runs **100% in the
visitor's browser** — files are never uploaded to a server.

Built for field survey work: waypoints become Google Earth placemarks and
report-ready Excel tables.

## Layout

```
crates/gpx-core/    Pure conversion library (parse GPX, write KML/KMZ/XLSX) + tests
crates/gpx-wasm/    wasm-bindgen bindings: convert(), summarize()
crates/gpx-server/  Tiny static server (tiny_http), assets embedded in the binary
web/index.html      Landing page + tool UI (English, no JS framework)
web/pkg/            wasm-pack output (generated)
sample.gpx          Realistic Garmin-style sample (waypoints + 2-segment track)
build.sh            One-command build
```

## Build

Prerequisites: `rustup` (stable), the `wasm32-unknown-unknown` target, and
`wasm-pack`.

```bash
rustup target add wasm32-unknown-unknown
./build.sh
```

`build.sh` compiles the WASM module, copies `index.html` + `pkg/` into
`crates/gpx-server/assets/`, and builds the server. Result: a single
self-contained binary at `target/release/gpx-server` (~1.3 MB).

## Run

```bash
PORT=8080 ./target/release/gpx-server
# -> http://0.0.0.0:8080
```

The server binds `0.0.0.0:$PORT` (default 8080) and serves only embedded
assets: `/`, `/pkg/gpx_wasm.js`, `/pkg/gpx_wasm_bg.wasm`, `/healthz`,
`/robots.txt`. It does no conversion itself, so it needs almost no CPU/RAM
and can run behind any reverse proxy / platform router (e.g. Altare App
Hosting with a Rust runtime, or any container/VM).

## Test

```bash
cargo test -p gpx-core
cargo run -p gpx-core --example convert -- sample.gpx /tmp/out
```

## Conversion details

- **Input**: GPX 1.1 / 1.0 — waypoints, routes, tracks (multi-segment).
  Name, description, elevation, time, and symbol are kept; vendor
  `<extensions>` are ignored safely. Large tracks (tens of thousands of
  points) are fine.
- **KML/KMZ**: Waypoints / Routes / Tracks folders; placemarks carry
  elevation, time, and symbol in ExtendedData. KMZ is a deflate zip
  containing `doc.kml`.
- **Excel**: `Waypoints`, `Track Points`, and `Summary` sheets (counts,
  total track distance via haversine, min/max elevation). Bold headers,
  freeze panes, autofilter on Waypoints. Times are written as the original
  ISO-8601 UTC text from the GPX file.
- **Errors**: non-GPX or empty files produce a clear English error message
  in the page; nothing crashes.

## Notes / known limitations

- `rust_xlsxwriter` needs its `wasm` feature on `wasm32` (JS `Date`),
  otherwise `Workbook::new()` panics on `SystemTime::now()`. This is wired
  as a target-specific dependency in `crates/gpx-core/Cargo.toml`.
- The `.wasm` is ~796 KB (~294 KB gzipped). `wasm-opt` is disabled in
  `crates/gpx-wasm/Cargo.toml` because the binaryen download was blocked in
  the build environment; re-enabling it would shrink the module further.
  The server does not gzip responses — put it behind a proxy that does, or
  accept the one-time ~0.8 MB download (cached for a day via Cache-Control).
- Ad slots in `web/index.html` are empty placeholders (`<!-- AD SLOT -->`)
  and the analytics snippet placeholder is a comment — fill both in before
  going live.
- Not yet: reverse conversion (KML/KMZ/CSV → GPX), map preview, GPX 1.1
  `metadata` name reuse for the document title.
