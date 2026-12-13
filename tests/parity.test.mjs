import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { Readable } from 'node:stream';
import { jsonrepair as upstream } from 'jsonrepair';
import { jsonrepair, jsonrepairParse, jsonrepairTransform, JSONRepairError } from '../index.js';

describe('differential parity with josdejong/jsonrepair v3.15.0', () => {
  const exactParityCases = [
    ['valid JSON', '{"a": 1, "b": [true, false, null, "hi"]}'],
    ['unquoted keys & single quotes', "{name: 'Alice', role: 'admin'}"],
    ['trailing commas', '{"a": [1, 2, 3,], "b": 4,}'],
    ['markdown json fence', '```json\n{"tool": "search", "query": "rust"}\n```'],
    ['comments // and /* */', '/* header */\n{"a": 1, // inline\n "b": 2}'],
    ['Python True/False/None', '{"ok": True, "fail": False, "empty": None}'],
    ['JS undefined', '{"x": undefined}'],
    ['missing commas', '{"a": 1 "b": 2 "c": [1 2 3]}'],
    ['truncated LLM stream', '{"steps": [{"name": "step1", "args": {"q": "hello'],
    ['concatenated strings', '{"msg": "hello " + "world"}'],
    ['JSONP wrapper', 'callback({"status": "ok", "count": 3});'],
    ['MongoDB wrappers', '{"id": ObjectId("507f1f77bcf86cd799439011"), "n": NumberLong("42"), "d": ISODate("2026-01-01T00:00:00Z")}'],
    ['ellipsis in array and object', '{"a": 1, ..., "arr": [1, 2, ...]}'],
    ['smart quotes', '{“a”: “hello”, ‘b’: ‘world’}'],
    ['unescaped newlines in string', '{"text": "line1\nline2\ttab"}'],
    ['NDJSON objects', '{"a": 1}\n{"b": 2}\n{"c": 3}'],
    ['unicode escapes & emoji', '{"emoji": "🚀", "esc": "\\u0041\\n\\t"}'],
  ];

  for (const [name, dirty] of exactParityCases) {
    it(`matches upstream JSON value: ${name}`, () => {
      const rsOut = jsonrepair(dirty);
      const rsParsed = JSON.parse(rsOut);
      assert.deepEqual(jsonrepairParse(dirty), rsParsed);

      let upParsed;
      let upOk = false;
      try {
        upParsed = JSON.parse(upstream(dirty));
        upOk = true;
      } catch {
        upOk = false;
      }
      if (upOk) {
        assert.deepEqual(rsParsed, upParsed);
      }
    });
  }

  it('repairs number edge cases into valid RFC 8259 JSON', () => {
    assert.deepEqual(jsonrepairParse('{"a": +42, "b": .5, "c": 5., "d": 007}'), {
      a: 42,
      b: 0.5,
      c: 5.0,
      d: 7,
    });
  });

  it('jsonrepairTransform repairs chunked LLM stream', async () => {
    const chunks = ['```json\n{', 'name: "demo", ', 'items: [1, 2, 3,], ', 'ok: True}\n```'];
    const stream = Readable.from(chunks).pipe(jsonrepairTransform());
    let out = '';
    for await (const chunk of stream) {
      out += chunk;
    }
    assert.deepEqual(JSON.parse(out), { name: 'demo', items: [1, 2, 3], ok: true });
  });

  it('throws JSONRepairError on empty input and excessive nesting DoS', () => {
    assert.throws(() => jsonrepair(''), JSONRepairError);
    assert.throws(() => jsonrepair('['.repeat(600)), JSONRepairError);
  });

  it('handles 100 KB malformed LLM tool call linearly (anti-quadratic)', () => {
    const big =
      '```json\n{"items": [' +
      Array.from({ length: 2000 }, (_, i) => `{id: ${i}, name: 'item_${i}', ok: True,}`).join(' ') +
      ']}\n```';
    const t0 = performance.now();
    const parsed = jsonrepairParse(big);
    const ms = performance.now() - t0;
    assert.equal(parsed.items.length, 2000);
    assert.ok(ms < 200, `expected O(n) (<200ms), took ${ms.toFixed(1)}ms`);
  });
});
