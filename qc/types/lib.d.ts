// What the checker knows of the library: the one place it is stated, and the checker trusts every line.
// It is stricter than TypeScript's own lib.d.ts where that one says more than a program can count on:
//  - out marks a parameter that only comes out of a value. One without a mark must be the same type on both sides.
//  - Array.isArray gives readonly unknown[]: writing to it could break the array's owner.
//  - Object.entries needs a type that names all keys to say anything of the values: a type may leave out keys the object has.
//  - JSON.stringify gives undefined for some objects (toJSON), JSON.parse gives unknown.
// The operators are functions like any other. == and != are left out: they convert.
interface More<out T> {}
interface All<out T> {}
interface Truthy {}
interface KeyOf<T> {}
interface At<T, K> {}
interface Single<K> {}
interface Both<out A, out B> {}
interface Over<Name, Keys, From, As, Opt, Ro> {}
type Exclude<T, U> = T extends U ? never : T;
type Extract<T, U> = T extends U ? T : never;
type Flatter<T> = T extends readonly (infer U)[] ? U : T;
interface Operators {
  "typeof"(value: unknown): string;
  "void"(value: unknown): undefined;
  "!"(value: unknown): boolean;
  "+"(value: number | string | boolean | null | undefined): number;
  "-"(value: number): number;
  "~"(value: number): number;
  "++"(value: number): number;
  "--"(value: number): number;
  "==="(left: unknown, right: unknown): boolean;
  "!=="(left: unknown, right: unknown): boolean;
  "+"(left: number, right: number): number;
  "+"(left: string, right: Printed): string;
  "+"(left: Printed, right: string): string;
  "-"(left: number, right: number): number;
  "*"(left: number, right: number): number;
  "/"(left: number, right: number): number;
  "%"(left: number, right: number): number;
  "**"(left: number, right: number): number;
  "+"(left: bigint, right: bigint): bigint;
  "-"(left: bigint, right: bigint): bigint;
  "*"(left: bigint, right: bigint): bigint;
  "/"(left: bigint, right: bigint): bigint;
  "%"(left: bigint, right: bigint): bigint;
  "**"(left: bigint, right: bigint): bigint;
  "&"(left: bigint, right: bigint): bigint;
  "|"(left: bigint, right: bigint): bigint;
  "^"(left: bigint, right: bigint): bigint;
  "<<"(left: bigint, right: bigint): bigint;
  ">>"(left: bigint, right: bigint): bigint;
  "<"(left: bigint, right: bigint): boolean;
  ">"(left: bigint, right: bigint): boolean;
  "<="(left: bigint, right: bigint): boolean;
  ">="(left: bigint, right: bigint): boolean;
  "-"(value: bigint): bigint;
  "++"(value: bigint): bigint;
  "--"(value: bigint): bigint;
  "~"(value: bigint): bigint;
  "&"(left: number, right: number): number;
  "|"(left: number, right: number): number;
  "^"(left: number, right: number): number;
  "<<"(left: number, right: number): number;
  ">>"(left: number, right: number): number;
  ">>>"(left: number, right: number): number;
  "<"(left: number, right: number): boolean;
  "<"(left: string, right: string): boolean;
  ">"(left: number, right: number): boolean;
  ">"(left: string, right: string): boolean;
  "<="(left: number, right: number): boolean;
  "<="(left: string, right: string): boolean;
  ">="(left: number, right: number): boolean;
  ">="(left: string, right: string): boolean;
  "in"(name: string, of: object): boolean;
  "instanceof"(value: unknown, of: object | ((...given: never[]) => unknown)): boolean;
}
// What + and a template turn into text without calling a method of the value.
type Printed = string | number | boolean | bigint | null | undefined;

interface Iterable<out T> {}

interface Iterator<out T, out R = unknown, N = unknown> {
  next(value?: N): IteratorResult<T, R>;
}
type IteratorResult<T, R = unknown> = { readonly done?: false; readonly value: T } | { readonly done: true; readonly value: R };
interface Generator<out T, out R = void, N = unknown> extends Iterable<T>, Iterator<T, R, N> {
  next(value?: N): IteratorStep<T, R>;
  return(): IteratorStep<T, R | undefined>;
  throw(why: unknown): IteratorStep<T, R>;
}
type IteratorStep<T, R = undefined> = { readonly done: false; readonly value: T } | { readonly done: true; readonly value: R };
interface IterableIterator<out T> extends Iterable<T>, Iterator<T, undefined, unknown> {
  drop(count: number): IterableIterator<T>;
  every(test: (item: T, index: number) => unknown): boolean;
  filter<S extends T>(test: (item: T, index: number) => item is S): IterableIterator<S>;
  filter(test: (item: T, index: number) => unknown): IterableIterator<T>;
  find(test: (item: T, index: number) => unknown): T | undefined;
  flatMap<U>(make: (item: T, index: number) => readonly U[]): IterableIterator<U>;
  forEach(use: (item: T, index: number) => void): void;
  map<U>(make: (item: T, index: number) => U): IterableIterator<U>;
  next(): IteratorStep<T>;
  reduce<U>(step: (sum: U, item: T, index: number) => U, from: U): U;
  some(test: (item: T, index: number) => unknown): boolean;
  take(count: number): IterableIterator<T>;
  toArray(): T[];
}
interface AsyncIterable<out T> {}
interface AsyncGenerator<out T, out R = void, N = unknown> extends AsyncIterable<T> {
  next(value?: N): Promise<IteratorStep<T, R>>;
  return(): Promise<IteratorStep<T, R | undefined>>;
}

// Promises of promises are one promise when they run, and here too. No other object has then, so await opens nothing else.
interface Promise<out T> {
  then<U>(use: (value: T) => U): Promise<U>;
  then<U>(use: (value: T) => U, fail: (why: unknown) => U): Promise<U>;
  catch<U>(fail: (why: unknown) => U): Promise<T | U>;
  finally(use: () => void): Promise<T>;
}
type PromiseSettledResult<T> = { readonly status: "fulfilled"; readonly value: T } | { readonly status: "rejected"; readonly reason: unknown };
interface PromiseConstructor {
  new <T>(run: (resolve: (value: T) => void, reject: (why: unknown) => void) => void): Promise<T>;
  all<A, B>(of: readonly [Promise<A>, Promise<B>]): Promise<[A, B]>;
  all<A, B, C>(of: readonly [Promise<A>, Promise<B>, Promise<C>]): Promise<[A, B, C]>;
  all<A, B, C, D>(of: readonly [Promise<A>, Promise<B>, Promise<C>, Promise<D>]): Promise<[A, B, C, D]>;
  all<A, B, C, D, E>(of: readonly [Promise<A>, Promise<B>, Promise<C>, Promise<D>, Promise<E>]): Promise<[A, B, C, D, E]>;
  all<T>(of: Iterable<Promise<T>>): Promise<T[]>;
  allSettled<T>(of: Iterable<Promise<T>>): Promise<PromiseSettledResult<T>[]>;
  any<T>(of: Iterable<Promise<T>>): Promise<T>;
  race<T>(of: Iterable<Promise<T>>): Promise<T>;
  reject(why: unknown): Promise<never>;
  resolve(): Promise<void>;
  resolve<T>(value: T): Promise<T>;
  withResolvers<T>(): { promise: Promise<T>; resolve: (value: T) => void; reject: (why: unknown) => void };
}
declare const Promise: PromiseConstructor;
declare function setTimeout(use: () => void, wait?: number): unknown;
declare function setInterval(use: () => void, wait?: number): unknown;
declare function clearTimeout(timer: unknown): void;
declare function clearInterval(timer: unknown): void;
declare function setImmediate(use: () => void): unknown;
declare function clearImmediate(timer: unknown): void;
declare function queueMicrotask(use: () => void): void;

interface ReadonlyArray<out T> extends Iterable<T> {
  toString(): string;
  readonly length: number;
  at(index: number): T | undefined;
  concat<U>(...others: (readonly U[])[]): (T | U)[];
  entries(): IterableIterator<readonly [number, T]>;
  every(test: (item: T, index: number, all: readonly T[]) => unknown): boolean;
  filter<S extends T>(test: (item: T, index: number, all: readonly T[]) => item is S): S[];
  filter(test: (item: T, index: number, all: readonly T[]) => unknown): T[];
  find<S extends T>(test: (item: T, index: number, all: readonly T[]) => item is S): S | undefined;
  find(test: (item: T, index: number, all: readonly T[]) => unknown): T | undefined;
  findIndex(test: (item: T, index: number, all: readonly T[]) => unknown): number;
  findLast(test: (item: T, index: number, all: readonly T[]) => unknown): T | undefined;
  findLastIndex(test: (item: T, index: number, all: readonly T[]) => unknown): number;
  flat(): Flatter<T>[];
  flatMap<U>(make: (item: T, index: number, all: readonly T[]) => readonly U[]): U[];
  forEach(use: (item: T, index: number, all: readonly T[]) => void): void;
  includes(item: unknown, from?: number): boolean;
  indexOf(item: unknown, from?: number): number;
  join(between?: string): string;
  keys(): IterableIterator<number>;
  lastIndexOf(item: unknown): number;
  map<U>(make: (item: T, index: number, all: readonly T[]) => U): U[];
  reduce<U>(step: (sum: U, item: T, index: number, all: readonly T[]) => U, from: U): U;
  reduceRight<U>(step: (sum: U, item: T, index: number, all: readonly T[]) => U, from: U): U;
  slice(from?: number, to?: number): T[];
  some(test: (item: T, index: number, all: readonly T[]) => unknown): boolean;
  toReversed(): T[];
  toSorted(order?: (a: T, b: T) => number): T[];
  toSpliced(from: number, count?: number): T[];
  values(): IterableIterator<T>;
}
interface Array<T> extends ReadonlyArray<T> {
  fill(value: T, from?: number, to?: number): T[];
  pop(): T | undefined;
  push(...items: T[]): number;
  reduce(step: (sum: T, item: T, index: number, all: readonly T[]) => T): T;
  reduce<U>(step: (sum: U, item: T, index: number, all: readonly T[]) => U, from: U): U;
  reverse(): T[];
  shift(): T | undefined;
  sort(order?: (a: T, b: T) => number): T[];
  splice(from: number, count?: number, ...items: T[]): T[];
  unshift(...items: T[]): number;
  with(index: number, item: T): T[];
}
interface ArrayConstructor {
  from<T>(items: Iterable<T>): T[];
  from<T, U>(items: Iterable<T>, make: (item: T, index: number) => U): U[];
  from<U>(items: { readonly length: number }, make: (item: unknown, index: number) => U): U[];
  isArray(value: unknown): value is readonly unknown[];
  of<T>(...items: T[]): T[];
}
declare const Array: ArrayConstructor;

interface ReadonlyMap<K, out V> extends Iterable<readonly [K, V]> {
  readonly size: number;
  entries(): IterableIterator<readonly [K, V]>;
  forEach(use: (value: V, key: K) => void): void;
  get(key: K): V | undefined;
  has(key: K): boolean;
  keys(): IterableIterator<K>;
  values(): IterableIterator<V>;
}
interface Map<K, V> extends ReadonlyMap<K, V> {
  clear(): void;
  delete(key: K): boolean;
  set(key: K, value: V): Map<K, V>;
}
interface MapConstructor {
  new <K, V>(entries?: Iterable<readonly [K, V]> | null): Map<K, V>;
  groupBy<K, T>(items: Iterable<T>, by: (item: T, index: number) => K): Map<K, T[]>;
}
declare const Map: MapConstructor;
interface WeakMap<K, V> {
  delete(key: K): boolean;
  get(key: K): V | undefined;
  has(key: K): boolean;
  set(key: K, value: V): WeakMap<K, V>;
}
interface WeakMapConstructor {
  new <K extends object, V>(entries?: Iterable<readonly [K, V]>): WeakMap<K, V>;
}
declare const WeakMap: WeakMapConstructor;

interface ReadonlySet<T> extends Iterable<T> {
  readonly size: number;
  difference(other: ReadonlySet<T>): Set<T>;
  entries(): IterableIterator<readonly [T, T]>;
  forEach(use: (item: T) => void): void;
  has(item: T): boolean;
  intersection(other: ReadonlySet<T>): Set<T>;
  isDisjointFrom(other: ReadonlySet<T>): boolean;
  isSubsetOf(other: ReadonlySet<T>): boolean;
  isSupersetOf(other: ReadonlySet<T>): boolean;
  keys(): IterableIterator<T>;
  symmetricDifference(other: ReadonlySet<T>): Set<T>;
  union(other: ReadonlySet<T>): Set<T>;
  values(): IterableIterator<T>;
}
interface Set<T> extends ReadonlySet<T> {
  add(item: T): Set<T>;
  clear(): void;
  delete(item: T): boolean;
}
interface SetConstructor {
  new <T>(items?: Iterable<T> | null): Set<T>;
}
declare const Set: SetConstructor;
interface WeakSet<T> {
  add(item: T): WeakSet<T>;
  delete(item: T): boolean;
  has(item: T): boolean;
}
interface WeakSetConstructor {
  new <T extends object>(items?: Iterable<T>): WeakSet<T>;
}
declare const WeakSet: WeakSetConstructor;
interface WeakRef<out T> {
  deref(): T | undefined;
}
interface WeakRefConstructor {
  new <T extends object>(to: T): WeakRef<T>;
}
declare const WeakRef: WeakRefConstructor;

interface RegExpMatchArray extends ReadonlyArray<string | undefined> {
  readonly 0: string;
  readonly groups?: Readonly<Record<string, string | undefined>> | undefined;
  readonly index?: number;
  readonly input?: string;
}
interface RegExpMatch extends RegExpMatchArray {
  readonly groups: Readonly<Record<string, string | undefined>> | undefined;
  readonly index: number;
  readonly input: string;
}
type RegExpExecArray = RegExpMatch;
interface ArrayBuffer {
  readonly byteLength: number;
  slice(from?: number, to?: number): ArrayBuffer;
}
declare const ArrayBuffer: { new (length: number): ArrayBuffer };
// Writing past the end does nothing, so an item can be written at any index.
interface TypedArray<T extends number | bigint, A> extends Iterable<T> {
  readonly buffer: ArrayBuffer;
  readonly byteLength: number;
  readonly byteOffset: number;
  readonly length: number;
  at(index: number): T | undefined;
  entries(): IterableIterator<[number, T]>;
  every(test: (item: T, index: number) => unknown): boolean;
  fill(value: T, from?: number, to?: number): A;
  filter(test: (item: T, index: number) => unknown): A;
  find(test: (item: T, index: number) => unknown): T | undefined;
  findIndex(test: (item: T, index: number) => unknown): number;
  forEach(use: (item: T, index: number) => void): void;
  includes(item: T, from?: number): boolean;
  indexOf(item: T, from?: number): number;
  join(between?: string): string;
  keys(): IterableIterator<number>;
  lastIndexOf(item: T): number;
  map(make: (item: T, index: number) => T): A;
  reduce(step: (sum: T, item: T, index: number) => T): T;
  reduce<U>(step: (sum: U, item: T, index: number) => U, from: U): U;
  reverse(): A;
  set(items: readonly T[] | TypedArray<T, A>, at?: number): void;
  slice(from?: number, to?: number): A;
  some(test: (item: T, index: number) => unknown): boolean;
  sort(order?: (a: T, b: T) => number): A;
  subarray(from?: number, to?: number): A;
  values(): IterableIterator<T>;
}
interface TypedArrayConstructor<T extends number | bigint, A> {
  new (length?: number): A;
  new (items: Iterable<T>): A;
  new (buffer: ArrayBuffer, at?: number, length?: number): A;
  readonly BYTES_PER_ELEMENT: number;
  from(items: Iterable<T>): A;
  of(...items: T[]): A;
}
interface Int8Array extends TypedArray<number, Int8Array> {}
declare const Int8Array: TypedArrayConstructor<number, Int8Array>;
interface Uint8Array extends TypedArray<number, Uint8Array> {}
declare const Uint8Array: TypedArrayConstructor<number, Uint8Array>;
type BufferCoding = "utf8" | "utf-8" | "hex" | "base64" | "base64url" | "latin1" | "ascii" | "binary" | "utf16le";
interface Buffer extends Uint8Array {
  equals(other: Uint8Array): boolean;
  readUInt8(at?: number): number;
  readUInt16BE(at?: number): number;
  readUInt16LE(at?: number): number;
  readUInt32BE(at?: number): number;
  readUInt32LE(at?: number): number;
  subarray(from?: number, to?: number): Buffer;
  toString(coding?: BufferCoding, from?: number, to?: number): string;
  write(text: string, at?: number): number;
}
declare const Buffer: {
  alloc(size: number, fill?: number | string): Buffer;
  byteLength(of: string | Uint8Array, coding?: BufferCoding): number;
  compare(a: Uint8Array, b: Uint8Array): number;
  concat(parts: readonly Uint8Array[], size?: number): Buffer;
  from(text: string, coding?: BufferCoding): Buffer;
  from(bytes: Uint8Array | ArrayBuffer | readonly number[]): Buffer;
  isBuffer(value: unknown): value is Buffer;
};
interface Uint8ClampedArray extends TypedArray<number, Uint8ClampedArray> {}
declare const Uint8ClampedArray: TypedArrayConstructor<number, Uint8ClampedArray>;
interface Int16Array extends TypedArray<number, Int16Array> {}
declare const Int16Array: TypedArrayConstructor<number, Int16Array>;
interface Uint16Array extends TypedArray<number, Uint16Array> {}
declare const Uint16Array: TypedArrayConstructor<number, Uint16Array>;
interface Int32Array extends TypedArray<number, Int32Array> {}
declare const Int32Array: TypedArrayConstructor<number, Int32Array>;
interface Uint32Array extends TypedArray<number, Uint32Array> {}
declare const Uint32Array: TypedArrayConstructor<number, Uint32Array>;
interface Float32Array extends TypedArray<number, Float32Array> {}
declare const Float32Array: TypedArrayConstructor<number, Float32Array>;
interface Float64Array extends TypedArray<number, Float64Array> {}
declare const Float64Array: TypedArrayConstructor<number, Float64Array>;
interface BigInt64Array extends TypedArray<bigint, BigInt64Array> {}
declare const BigInt64Array: TypedArrayConstructor<bigint, BigInt64Array>;
interface BigUint64Array extends TypedArray<bigint, BigUint64Array> {}
declare const BigUint64Array: TypedArrayConstructor<bigint, BigUint64Array>;
interface DataView {
  readonly buffer: ArrayBuffer;
  readonly byteLength: number;
  readonly byteOffset: number;
  getBigInt64(at: number, little?: boolean): bigint;
  setBigInt64(at: number, value: bigint, little?: boolean): void;
  getBigUint64(at: number, little?: boolean): bigint;
  setBigUint64(at: number, value: bigint, little?: boolean): void;
  getFloat32(at: number, little?: boolean): number;
  setFloat32(at: number, value: number, little?: boolean): void;
  getFloat64(at: number, little?: boolean): number;
  setFloat64(at: number, value: number, little?: boolean): void;
  getInt16(at: number, little?: boolean): number;
  setInt16(at: number, value: number, little?: boolean): void;
  getInt32(at: number, little?: boolean): number;
  setInt32(at: number, value: number, little?: boolean): void;
  getInt8(at: number): number;
  setInt8(at: number, value: number): void;
  getUint16(at: number, little?: boolean): number;
  setUint16(at: number, value: number, little?: boolean): void;
  getUint32(at: number, little?: boolean): number;
  setUint32(at: number, value: number, little?: boolean): void;
  getUint8(at: number): number;
  setUint8(at: number, value: number): void;
}
declare const DataView: { new (buffer: ArrayBuffer, at?: number, length?: number): DataView };

interface RegExp {
  readonly flags: string;
  readonly global: boolean;
  lastIndex: number;
  readonly source: string;
  exec(text: string): RegExpMatch | null;
  test(text: string): boolean;
}
interface RegExpConstructor {
  new (source: string, flags?: string): RegExp;
}
declare const RegExp: RegExpConstructor;

interface String extends Iterable<string> {
  readonly length: number;
  at(index: number): string | undefined;
  charAt(index: number): string;
  charCodeAt(index: number): number;
  codePointAt(index: number): number | undefined;
  concat(...others: string[]): string;
  endsWith(end: string, at?: number): boolean;
  includes(part: string, from?: number): boolean;
  indexOf(part: string, from?: number): number;
  lastIndexOf(part: string, from?: number): number;
  localeCompare(other: string): number;
  match(what: string | RegExp): RegExpMatchArray | null;
  matchAll(what: RegExp): IterableIterator<RegExpMatch>;
  normalize(form?: "NFC" | "NFD" | "NFKC" | "NFKD"): string;
  padEnd(length: number, fill?: string): string;
  padStart(length: number, fill?: string): string;
  repeat(times: number): string;
  replace(what: string | RegExp, by: string): string;
  replace(what: string | RegExp, by: (match: string, ...rest: unknown[]) => string): string;
  replaceAll(what: string | RegExp, by: string): string;
  replaceAll(what: string | RegExp, by: (match: string, ...rest: unknown[]) => string): string;
  search(what: string | RegExp): number;
  slice(from?: number, to?: number): string;
  split(at: string, limit?: number): string[];
  split(at: RegExp, limit?: number): (string | undefined)[];
  startsWith(start: string, from?: number): boolean;
  substring(from: number, to?: number): string;
  toLocaleLowerCase(): string;
  toLocaleUpperCase(): string;
  toLowerCase(): string;
  toString(): string;
  toUpperCase(): string;
  trim(): string;
  trimEnd(): string;
  trimStart(): string;
}
interface StringConstructor {
  (value?: unknown): string;
  fromCharCode(...codes: number[]): string;
  fromCodePoint(...codes: number[]): string;
}
declare const String: StringConstructor;

interface Number {
  toExponential(digits?: number): string;
  toFixed(digits?: number): string;
  toLocaleString(): string;
  toPrecision(digits?: number): string;
  toString(radix?: number): string;
}
interface NumberConstructor {
  (value?: unknown): number;
  readonly EPSILON: number;
  readonly MAX_SAFE_INTEGER: number;
  readonly MAX_VALUE: number;
  readonly MIN_SAFE_INTEGER: number;
  readonly MIN_VALUE: number;
  readonly NEGATIVE_INFINITY: number;
  readonly POSITIVE_INFINITY: number;
  isSafeInteger(value: unknown): boolean;
  parseFloat(text: string): number;
  parseInt(text: string, radix?: number): number;
  isFinite(value: unknown): boolean;
  isInteger(value: unknown): boolean;
  isNaN(value: unknown): boolean;
}
declare const Number: NumberConstructor;
declare function parseFloat(text: string): number;
declare function parseInt(text: string, radix?: number): number;
declare function isFinite(value: number): boolean;
declare function isNaN(value: number): boolean;
interface Boolean {
  toString(): string;
}
interface BooleanConstructor {
  (value?: unknown): boolean;
}
declare const Boolean: BooleanConstructor;
interface BigIntConstructor {
  (value: string | number | bigint | boolean): bigint;
  asIntN(bits: number, value: bigint): bigint;
  asUintN(bits: number, value: bigint): bigint;
}
interface BigInt {
  toLocaleString(): string;
  toString(radix?: number): string;
}
declare const BigInt: BigIntConstructor;
interface SymbolConstructor {
  (name?: string): symbol;
  for(name: string): symbol;
  readonly asyncDispose: symbol;
  readonly asyncIterator: symbol;
  readonly dispose: symbol;
  readonly iterator: symbol;
}
declare const Symbol: SymbolConstructor;

class Error {
  name: string = "Error";
  message: string;
  readonly stack?: string;
  readonly cause?: unknown;
  constructor(message: string = "", options?: ErrorOptions) { this.message = message; }
}
class TypeError extends Error {}
class RangeError extends Error {}
class SyntaxError extends Error {}
class ReferenceError extends Error {}
class URIError extends Error {}
class EvalError extends Error {}

interface Math {
  readonly E: number;
  readonly LN10: number;
  readonly LN2: number;
  readonly LOG10E: number;
  readonly LOG2E: number;
  readonly PI: number;
  readonly SQRT1_2: number;
  readonly SQRT2: number;
  abs(x: number): number;
  acos(x: number): number;
  acosh(x: number): number;
  asin(x: number): number;
  asinh(x: number): number;
  atan(x: number): number;
  atan2(y: number, x: number): number;
  atanh(x: number): number;
  cbrt(x: number): number;
  ceil(x: number): number;
  clz32(x: number): number;
  cos(x: number): number;
  cosh(x: number): number;
  exp(x: number): number;
  expm1(x: number): number;
  floor(x: number): number;
  fround(x: number): number;
  hypot(...values: number[]): number;
  imul(a: number, b: number): number;
  log(x: number): number;
  log10(x: number): number;
  log1p(x: number): number;
  log2(x: number): number;
  max(...values: number[]): number;
  min(...values: number[]): number;
  pow(base: number, power: number): number;
  random(): number;
  round(x: number): number;
  sign(x: number): number;
  sin(x: number): number;
  sinh(x: number): number;
  sqrt(x: number): number;
  tan(x: number): number;
  tanh(x: number): number;
  trunc(x: number): number;
}
declare const Math: Math;

interface Date {
  getDate(): number;
  getUTCDate(): number;
  getDay(): number;
  getUTCDay(): number;
  getFullYear(): number;
  getUTCFullYear(): number;
  getHours(): number;
  getUTCHours(): number;
  getMilliseconds(): number;
  getUTCMilliseconds(): number;
  getMinutes(): number;
  getUTCMinutes(): number;
  getMonth(): number;
  getUTCMonth(): number;
  getSeconds(): number;
  getUTCSeconds(): number;
  getTime(): number;
  getTimezoneOffset(): number;
  setDate(day: number): number;
  setUTCDate(day: number): number;
  setFullYear(year: number, month?: number, day?: number): number;
  setUTCFullYear(year: number, month?: number, day?: number): number;
  setHours(hour: number, minute?: number, second?: number, ms?: number): number;
  setUTCHours(hour: number, minute?: number, second?: number, ms?: number): number;
  setMilliseconds(ms: number): number;
  setUTCMilliseconds(ms: number): number;
  setMinutes(minute: number, second?: number, ms?: number): number;
  setUTCMinutes(minute: number, second?: number, ms?: number): number;
  setMonth(month: number, day?: number): number;
  setUTCMonth(month: number, day?: number): number;
  setSeconds(second: number, ms?: number): number;
  setUTCSeconds(second: number, ms?: number): number;
  setTime(ms: number): number;
  toDateString(): string;
  toISOString(): string;
  toLocaleDateString(): string;
  toLocaleString(): string;
  toLocaleTimeString(): string;
  toString(): string;
  toTimeString(): string;
  toUTCString(): string;
  toJSON(): string | null;
  valueOf(): number;
}
interface DateConstructor {
  (): string;
  new (when?: number | string | Date): Date;
  new (year: number, month: number, day?: number, hour?: number, minute?: number, second?: number, ms?: number): Date;
  UTC(year: number, month?: number, day?: number, hour?: number, minute?: number, second?: number, ms?: number): number;
  now(): number;
  parse(text: string): number;
}
declare const Date: DateConstructor;

interface JSON {
  parse(text: string, revive?: (key: string, value: unknown) => unknown): unknown;
  stringify(value: string | number | boolean | null, pick?: null, indent?: number | string): string;
  stringify(value: unknown, pick?: null | readonly string[] | ((key: string, value: unknown) => unknown), indent?: number | string): string | undefined;
}
declare const JSON: JSON;

// The checker reads a call of assign as the fields it sets.
interface ObjectConstructor {
  assign<T extends object>(target: T, ...from: never[]): T;
  entries<T>(of: Readonly<Record<string, T>>): [string, T][];
  entries(of: object): [string, unknown][];
  freeze<T>(value: T): Readonly<T>;
  fromEntries<T>(entries: Iterable<readonly [string, T]>): Record<string, T>;
  groupBy<T, K extends string>(items: Iterable<T>, by: (item: T, index: number) => K): { [P in K]?: T[] };
  hasOwn(of: object, key: string | symbol): boolean;
  is(a: unknown, b: unknown): boolean;
  isFrozen(value: unknown): boolean;
  keys(of: object): string[];
  values<T>(of: Readonly<Record<string, T>>): T[];
  values(of: object): unknown[];
}
declare const Object: ObjectConstructor;

interface Console {
  debug(...values: unknown[]): void;
  error(...values: unknown[]): void;
  info(...values: unknown[]): void;
  log(...values: unknown[]): void;
  warn(...values: unknown[]): void;
}
declare const console: Console;
interface Process {
  readonly argv: readonly string[];
  readonly env: Readonly<Record<string, string | undefined>>;
  readonly stdout: { write(text: string): boolean };
  readonly stderr: { write(text: string): boolean };
  readonly execPath: string;
  readonly pid: number;
  readonly platform: string;
  readonly version: string;
  exitCode?: number;
  cwd(): string;
  exit(code?: number): never;
  memoryUsage(): { readonly rss: number; readonly heapTotal: number; readonly heapUsed: number; readonly external: number; readonly arrayBuffers: number };
  on(name: string, run: (...given: unknown[]) => void): Process;
  uptime(): number;
}
declare const process: Process;
interface Performance {
  now(): number;
}
declare const performance: Performance;

declare function decodeURIComponent(text: string): string;
declare function encodeURIComponent(text: string): string;
declare function decodeURI(text: string): string;
declare function encodeURI(text: string): string;

interface TextEncoder {
  encode(text?: string): Uint8Array;
}
interface TextDecoder {
  decode(bytes?: Uint8Array): string;
}
declare const TextEncoder: { new (): TextEncoder };
declare const TextDecoder: { new (coding?: "utf-8" | "utf8"): TextDecoder };

// Decorators. What a decorator adds with addInitializer to a method, a getter or a setter runs before the fields are set, so its this is only an object.
// The access of a field gives unknown: it takes any object, also one that is not of the class.
type DecoratorNote = {
  readonly metadata: undefined;
  readonly name: string | symbol;
  readonly private: boolean;
  readonly static: boolean;
};
interface ClassDecoratorContext<Class = unknown> {
  readonly kind: "class";
  readonly metadata: undefined;
  readonly name: string | undefined;
  addInitializer(initializer: (this: Class) => void): void;
}
type ClassMethodDecoratorContext<This = never, Value = unknown> = DecoratorNote & {
  readonly access: { get(object: This): Value; has(object: object): boolean };
  readonly kind: "method";
  addInitializer(initializer: (this: object) => void): void;
};
type ClassGetterDecoratorContext<This = never, Value = unknown> = DecoratorNote & {
  readonly access: { get(object: This): Value; has(object: object): boolean };
  readonly kind: "getter";
  addInitializer(initializer: (this: object) => void): void;
};
type ClassSetterDecoratorContext<This = never, Value = never> = DecoratorNote & {
  readonly access: { has(object: object): boolean; set(object: This, value: Value): void };
  readonly kind: "setter";
  addInitializer(initializer: (this: object) => void): void;
};
interface ClassFieldDecoratorContext<This = object, out Value = unknown> {
  readonly metadata: undefined;
  readonly name: string | symbol;
  readonly private: boolean;
  readonly static: boolean;
  readonly access: { get(object: object): unknown; has(object: object): boolean };
  readonly kind: "field";
  addInitializer(initializer: (this: This) => void): void;
}
interface ClassAccessorDecoratorContext<This = object, out Value = unknown> {
  readonly metadata: undefined;
  readonly name: string | symbol;
  readonly private: boolean;
  readonly static: boolean;
  readonly access: { get(object: object): unknown; has(object: object): boolean };
  readonly kind: "accessor";
  addInitializer(initializer: (this: This) => void): void;
}
type ClassAccessorDecoratorTarget<This, Value> = {
  get: (this: This) => Value;
  set: (this: This, value: Value) => void;
};
type ClassAccessorDecoratorResult<This, Value> = {
  get?: (this: This) => Value;
  init?: (this: This, value: Value) => Value;
  set?: (this: This, value: Value) => void;
};
type ClassMemberDecoratorContext = ClassMethodDecoratorContext | ClassGetterDecoratorContext | ClassSetterDecoratorContext | ClassFieldDecoratorContext | ClassAccessorDecoratorContext;
type DecoratorContext = ClassDecoratorContext | ClassMemberDecoratorContext;
type ErrorOptions = { readonly cause?: unknown };
type Disposable = { [Symbol.dispose](): void };
type AsyncDisposable = { [Symbol.asyncDispose](): Promise<void> };
type PropertyKey = string | number | symbol;
declare function structuredClone(value: unknown): unknown;

type NumberFormatOptions = { currency?: string; currencyDisplay?: "code" | "symbol" | "narrowSymbol" | "name"; maximumFractionDigits?: number; maximumSignificantDigits?: number; minimumFractionDigits?: number; minimumIntegerDigits?: number; minimumSignificantDigits?: number; notation?: "standard" | "scientific" | "engineering" | "compact"; signDisplay?: "auto" | "never" | "always" | "exceptZero" | "negative"; style?: "decimal" | "percent" | "currency" | "unit"; unit?: string; unitDisplay?: "short" | "long" | "narrow"; useGrouping?: boolean };
type DateTimeFormatOptions = { dateStyle?: "full" | "long" | "medium" | "short"; day?: "numeric" | "2-digit"; era?: "long" | "short" | "narrow"; hour?: "numeric" | "2-digit"; hour12?: boolean; hourCycle?: "h11" | "h12" | "h23" | "h24"; minute?: "numeric" | "2-digit"; month?: "numeric" | "2-digit" | "long" | "short" | "narrow"; second?: "numeric" | "2-digit"; timeStyle?: "full" | "long" | "medium" | "short"; timeZone?: string; timeZoneName?: "short" | "long"; weekday?: "long" | "short" | "narrow"; year?: "numeric" | "2-digit" };
interface FormatPart { readonly type: string; readonly value: string }
interface NumberFormat { format(value: number | bigint): string; formatToParts(value: number | bigint): FormatPart[] }
interface DateTimeFormat { format(date?: Date | number): string; formatToParts(date?: Date | number): FormatPart[]; formatRange(from: Date | number, to: Date | number): string }
interface PluralRules { select(value: number): "zero" | "one" | "two" | "few" | "many" | "other" }
interface Collator { readonly compare: (a: string, b: string) => number }
interface RelativeTimeFormat { format(value: number, unit: "year" | "quarter" | "month" | "week" | "day" | "hour" | "minute" | "second" | "years" | "quarters" | "months" | "weeks" | "days" | "hours" | "minutes" | "seconds"): string }
interface ListFormat { format(items: Iterable<string>): string }
declare const Intl: {
  readonly NumberFormat: { new (locales?: string | readonly string[], options?: NumberFormatOptions): NumberFormat };
  readonly DateTimeFormat: { new (locales?: string | readonly string[], options?: DateTimeFormatOptions): DateTimeFormat };
  readonly PluralRules: { new (locales?: string | readonly string[], options?: { type?: "cardinal" | "ordinal" }): PluralRules };
  readonly Collator: { new (locales?: string | readonly string[], options?: { numeric?: boolean; sensitivity?: "base" | "accent" | "case" | "variant"; caseFirst?: "upper" | "lower" | "false" }): Collator };
  readonly RelativeTimeFormat: { new (locales?: string | readonly string[], options?: { numeric?: "always" | "auto"; style?: "long" | "short" | "narrow" }): RelativeTimeFormat };
  readonly ListFormat: { new (locales?: string | readonly string[], options?: { style?: "long" | "short" | "narrow"; type?: "conjunction" | "disjunction" | "unit" }): ListFormat };
};

interface URLSearchParams extends Iterable<[string, string]> {
  readonly size: number;
  append(name: string, value: string): void;
  delete(name: string, value?: string): void;
  entries(): IterableIterator<[string, string]>;
  forEach(run: (value: string, name: string) => void): void;
  get(name: string): string | null;
  getAll(name: string): string[];
  has(name: string, value?: string): boolean;
  keys(): IterableIterator<string>;
  set(name: string, value: string): void;
  sort(): void;
  toString(): string;
  values(): IterableIterator<string>;
}
declare const URLSearchParams: { new (from?: string | Iterable<readonly [string, string]> | Readonly<Record<string, string>>): URLSearchParams };
interface URL {
  hash: string;
  host: string;
  hostname: string;
  href: string;
  readonly origin: string;
  password: string;
  pathname: string;
  port: string;
  protocol: string;
  search: string;
  readonly searchParams: URLSearchParams;
  username: string;
  toJSON(): string;
  toString(): string;
}
declare const URL: { new (url: string | URL, base?: string | URL): URL; canParse(url: string, base?: string): boolean; parse(url: string, base?: string): URL | null };

type Function = (...given: never[]) => unknown;
interface Headers extends Iterable<[string, string]> {
  append(name: string, value: string): void;
  delete(name: string): void;
  entries(): IterableIterator<[string, string]>;
  forEach(run: (value: string, name: string) => void): void;
  get(name: string): string | null;
  has(name: string): boolean;
  keys(): IterableIterator<string>;
  set(name: string, value: string): void;
  values(): IterableIterator<string>;
}
type HeadersInit = Headers | Readonly<Record<string, string>> | readonly (readonly [string, string])[];
declare const Headers: { new (from?: HeadersInit): Headers };
interface AbortSignal {
  readonly aborted: boolean;
  readonly reason: unknown;
  addEventListener(name: "abort", run: () => void, options?: { readonly once?: boolean }): void;
  removeEventListener(name: "abort", run: () => void): void;
  throwIfAborted(): void;
}
declare const AbortSignal: { abort(why?: unknown): AbortSignal; any(of: readonly AbortSignal[]): AbortSignal; timeout(wait: number): AbortSignal };
interface AbortController {
  readonly signal: AbortSignal;
  abort(why?: unknown): void;
}
declare const AbortController: { new (): AbortController };
type BodyInit = string | Uint8Array | ArrayBuffer | URLSearchParams;
type RequestInit = { readonly method?: string; readonly headers?: HeadersInit; readonly body?: BodyInit | null; readonly signal?: AbortSignal | null; readonly redirect?: "follow" | "error" | "manual" };
interface Request {
  readonly bodyUsed: boolean;
  readonly headers: Headers;
  readonly method: string;
  readonly signal: AbortSignal;
  readonly url: string;
  arrayBuffer(): Promise<ArrayBuffer>;
  clone(): Request;
  json(): Promise<unknown>;
  text(): Promise<string>;
}
declare const Request: { new (url: string | URL | Request, how?: RequestInit): Request };
interface Response {
  readonly bodyUsed: boolean;
  readonly headers: Headers;
  readonly ok: boolean;
  readonly redirected: boolean;
  readonly status: number;
  readonly statusText: string;
  readonly url: string;
  arrayBuffer(): Promise<ArrayBuffer>;
  clone(): Response;
  json(): Promise<unknown>;
  text(): Promise<string>;
}
type ResponseInit = { readonly status?: number; readonly statusText?: string; readonly headers?: HeadersInit };
declare const Response: { new (body?: BodyInit | null, how?: ResponseInit): Response; error(): Response; json(value: unknown, how?: ResponseInit): Response; redirect(url: string | URL, status?: number): Response };
declare function fetch(url: string | URL | Request, how?: RequestInit): Promise<Response>;
