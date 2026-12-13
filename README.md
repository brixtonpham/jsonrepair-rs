# jsonrepair-rs

Fast, single-pass O(n) Rust drop-in replacement for [`josdejong/jsonrepair`](https://github.com/josdejong/jsonrepair), backed by NAPI-RS (`#![deny(unsafe_code)]`, zero runtime npm dependencies).

## Benchmarks

Measured on Apple Silicon (`darwin arm64`, Node `v26.13.1`, `jsonrepair-rs 0.1.0` vs `jsonrepair 3.15.0`, warmed up, median latency via [`demos/bench_jsonrepair.mjs`](demos/bench_jsonrepair.mjs)):

| Workload | Size | `jsonrepair` (ms) | `jsonrepair-rs` (ms) | Speedup |
|---|---:|---:|---:|---:|
| LLM tool call (5 KB) | 4.8 KB | 0.206 | 0.020 | **10.4x** |
| LLM tool call (100 KB) | 96.5 KB | 6.836 | 0.386 | **17.7x** |
| LLM tool call (1 MB) | 982.3 KB | 1,140.458 | 4.008 | **284.5x** |
| Truncated stream (200 KB) | 216.6 KB | 6.716 | 0.764 | **8.8x** |

## Features

- **Drop-in `jsonrepair` API**: `jsonrepair(text)`, `jsonrepairParse(text)` (repair + `JSON.parse` in one call), `jsonrepairTransform()` (Node.js `Transform` stream for chunked LLM output), and `JSONRepairError`.
- **Single-pass O(n) state machine**: linear scaling on multi-MB malformed LLM payloads with bounded recursion depth (`MAX_DEPTH = 512`) to prevent stack overflow DoS.
- **Broad LLM & real-world repairs**: markdown code fences (including leading/trailing prose), `//` / `/* */` / `#` comments, unquoted keys & URLs, single/curly quotes, unescaped inner quotes, trailing & missing commas, missing colons/values, Python `True`/`False`/`None`, JS `undefined`/`NaN`/`Infinity`, concatenated strings, MongoDB/BSON wrappers (`ObjectId`, `ISODate`, `NumberLong`, `NumberInt`, `NumberDecimal`), JSONP callbacks, ellipsis `...`, NDJSON streams, and truncated output.

## Installation

```bash
npm install jsonrepair-rs
```

## Quick Start

```js
const { jsonrepair, jsonrepairParse, jsonrepairTransform } = require('jsonrepair-rs');

const fixed = jsonrepair("```json\n{name: 'Alice', active: True,}\n```");
// => '{"name":"Alice","active":true}'

const obj = jsonrepairParse("{name: 'Alice', active: True,}");
// => { name: 'Alice', active: true }
```

## License

MIT
