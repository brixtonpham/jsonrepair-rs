import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { jsonrepair, jsonrepairParse, JSONRepairError } from '../index.js';

describe('blind audit P0/P1 regression suite', () => {
  it('handles non-string input with TypeError', () => {
    assert.throws(() => jsonrepair(123), TypeError);
  });

  it('P0-1: recursive MongoDB wrappers bounded by MAX_DEPTH (no SIGSEGV)', () => {
    assert.throws(() => jsonrepair('ObjectId('.repeat(600)), JSONRepairError);
    assert.throws(() => jsonrepair('ObjectId('.repeat(50000)), JSONRepairError);
  });

  it('P0-2: empty/truncated MongoDB wrappers emit valid RFC 8259 JSON', () => {
    for (const input of [
      '{"a": ObjectId(}',
      '[1, ObjectId(]',
      '{"a": ObjectId(, "b": 1}',
      'ObjectId(ObjectId(',
      '{"a": ObjectId()}',
    ]) {
      const out = jsonrepair(input);
      assert.doesNotThrow(() => JSON.parse(out), `invalid JSON for ${input}: ${out}`);
    }
  });

  it('P0-3: trailing decimal before exponent emits valid RFC 8259 JSON', () => {
    assert.equal(jsonrepair('5.e2'), '5.0e2');
    assert.equal(JSON.parse(jsonrepair('5.e2')), 500);
    assert.equal(jsonrepair('5.e+2'), '5.0e+2');
    assert.equal(jsonrepair('-0.e1'), '-0.0e1');
    assert.equal(JSON.parse(jsonrepair('-0.e1')), -0);
  });

  it('P1-5: markdown fence with leading and trailing LLM prose extracts JSON', () => {
    const input = 'Sure! Here is the JSON:\n```json\n{"a": 1, "b": true}\n```\nHope this helps!';
    assert.deepEqual(jsonrepairParse(input), { a: 1, b: true });
  });

  it('P1-6: unescaped inner double quotes inside string are escaped cleanly', () => {
    assert.deepEqual(jsonrepairParse('{"a": "hello "world"", "b": 2}'), {
      a: 'hello "world"',
      b: 2,
    });
  });

  it('P1-7: unquoted URLs and inline comments after unquoted values', () => {
    assert.deepEqual(jsonrepairParse('{url: https://example.com/a/b}'), {
      url: 'https://example.com/a/b',
    });
    assert.deepEqual(jsonrepairParse('{a: hello // comment\n, b: 2}'), {
      a: 'hello',
      b: 2,
    });
  });

  it('P1-8: Infinity, -Infinity, NaN handled consistently as null', () => {
    assert.deepEqual(jsonrepairParse('{a: Infinity, b: -Infinity, c: NaN}'), {
      a: null,
      b: null,
      c: null,
    });
  });

  it('P1-9: NDJSON works for primitive lines (numbers, booleans, null)', () => {
    assert.deepEqual(jsonrepairParse('1\n2\n3'), [1, 2, 3]);
    assert.deepEqual(jsonrepairParse('true\nfalse\nnull'), [true, false, null]);
  });

  it('P1-10: NumberLong unwraps numbers, strings, and escaped quotes matching upstream', () => {
    assert.deepEqual(jsonrepairParse('{"a": NumberLong(42)}'), { a: 42 });
    assert.deepEqual(jsonrepairParse('{"a": NumberLong("42")}'), { a: '42' });
    assert.deepEqual(jsonrepairParse('{"a": NumberLong("1\\"2")}'), { a: '1"2' });
  });

  it('P1-12: Unicode whitespace (U+2000..U+200A, U+202F, U+205F, U+3000) skipped', () => {
    assert.deepEqual(jsonrepairParse('{\u2000"a":\u20031,\u3000"b": 2}'), { a: 1, b: 2 });
  });
});
