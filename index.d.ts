import type { Transform } from 'node:stream';

export class JSONRepairError extends Error {
  position: number;
  constructor(message: string, position: number);
}

export interface JsonRepairTransformOptions {
  /** Maximum buffered stream size in bytes (default: 64 MiB). */
  maxBytes?: number;
}

/**
 * Repair a malformed JSON string into valid RFC 8259 JSON.
 */
export function jsonrepair(text: string): string;

/**
 * Repair a malformed JSON string and parse it directly into a JS value.
 */
export function jsonrepairParse(text: string): unknown;

/**
 * Create a Node.js Transform stream that repairs chunked malformed JSON input.
 */
export function jsonrepairTransform(options?: JsonRepairTransformOptions): Transform;
