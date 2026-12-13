'use strict';

const { Transform } = require('node:stream');
const { jsonrepairNative } = require('./native.js');

class JSONRepairError extends Error {
  constructor(message, position) {
    super(message);
    this.name = 'JSONRepairError';
    this.position = position;
  }
}

function parsePosition(msg) {
  const m = /at position (\d+)$/.exec(msg);
  return m ? Number(m[1]) : 0;
}

/**
 * Repair a malformed JSON string into valid RFC 8259 JSON.
 * Single FFI crossing (string -> string) in O(n) time.
 */
function jsonrepair(text) {
  if (typeof text !== 'string') {
    throw new TypeError(`Expected string input, got ${typeof text}`);
  }
  try {
    return jsonrepairNative(text);
  } catch (err) {
    const msg = err && err.message ? err.message : String(err);
    throw new JSONRepairError(msg, parsePosition(msg));
  }
}

/**
 * Repair a malformed JSON string and parse it into a JS value in one call.
 */
function jsonrepairParse(text) {
  return JSON.parse(jsonrepair(text));
}

/**
 * Create a Node.js Transform stream that buffers chunked malformed JSON (e.g. LLM output
 * streams) and emits valid repaired JSON on flush.
 */
function jsonrepairTransform(options = {}) {
  const chunks = [];
  let totalBytes = 0;
  const maxBytes =
    typeof options.maxBytes === 'number' && Number.isFinite(options.maxBytes) && options.maxBytes > 0
      ? options.maxBytes
      : 64 * 1024 * 1024;

  return new Transform({
    decodeStrings: true,
    encoding: 'utf8',
    transform(chunk, _enc, callback) {
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk), 'utf8');
      totalBytes += buf.length;
      if (totalBytes > maxBytes) {
        callback(new JSONRepairError(`Stream input exceeds maxBytes (${maxBytes})`, totalBytes));
        return;
      }
      chunks.push(buf);
      callback();
    },
    flush(callback) {
      try {
        const full = Buffer.concat(chunks).toString('utf8');
        chunks.length = 0;
        if (full.length > 0) {
          this.push(jsonrepair(full));
        }
        callback();
      } catch (err) {
        callback(err);
      }
    },
  });
}

module.exports = {
  jsonrepair,
  jsonrepairParse,
  jsonrepairTransform,
  JSONRepairError,
  default: jsonrepair,
};
