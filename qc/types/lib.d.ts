// What the checker knows of the library: the one place it is stated, and the checker trusts every line.
// It is stricter than TypeScript's own lib.d.ts where that one says more than a program can count on:
//  - out marks a parameter that only comes out of a value. One without a mark must be the same type on both sides.
//  - Array.isArray gives readonly unknown[]: writing to it could break the array's owner.
//  - Object.entries needs a type that names all keys to say anything of the values: a type may leave out keys the object has.
//  - JSON.stringify gives undefined for some objects (toJSON), JSON.parse gives unknown.
// The operators are functions like any other. == and != are left out: they convert.
interface More<out T> {}
interface Truthy {}
type Exclude<T, U> = T extends U ? never : T;
type Extract<T, U> = T extends U ? T : never;
interface Operators {
  "typeof"(value: unknown): string;
  "void"(value: unknown): undefined;
  "!"(value: unknown): boolean;
  "+"(value: number): number;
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
  "instanceof"(value: unknown, of: object): boolean;
}
// What + and a template turn into text without calling a method of the value.
type Printed = string | number | boolean | bigint | null | undefined;

interface Iterable<out T> {}

// next gives undefined at the end: a generator that returns something else is refused.
interface Generator<out T, out R = void, out N = unknown> extends Iterable<T> {
  next(): { readonly done: boolean; readonly value: T | undefined };
}
interface AsyncIterable<out T> {}
interface AsyncGenerator<out T, out R = void, out N = unknown> extends AsyncIterable<T> {
  next(): Promise<{ readonly done: boolean; readonly value: T | undefined }>;
}

// Promises of promises are one promise when they run, and here too. No other object has then, so await opens nothing else.
interface Promise<out T> {
  then<U>(use: (value: T) => U): Promise<U>;
  then<U>(use: (value: T) => U, fail: (why: unknown) => U): Promise<U>;
  catch<U>(fail: (why: unknown) => U): Promise<T | U>;
  finally(use: () => void): Promise<T>;
}
interface PromiseConstructor {
  new <T>(run: (resolve: (value: T) => void, reject: (why: unknown) => void) => void): Promise<T>;
  all<A, B>(of: readonly [Promise<A>, Promise<B>]): Promise<[A, B]>;
  all<A, B, C>(of: readonly [Promise<A>, Promise<B>, Promise<C>]): Promise<[A, B, C]>;
  all<T>(of: Iterable<Promise<T>>): Promise<T[]>;
  race<T>(of: Iterable<Promise<T>>): Promise<T>;
  reject(why: unknown): Promise<never>;
  resolve(): Promise<void>;
  resolve<T>(value: T): Promise<T>;
}
declare const Promise: PromiseConstructor;
declare function setTimeout(use: () => void, wait?: number): unknown;
declare function clearTimeout(timer: unknown): void;
declare function setImmediate(use: () => void): unknown;
declare function clearImmediate(timer: unknown): void;
declare function queueMicrotask(use: () => void): void;

interface ReadonlyArray<out T> extends Iterable<T> {
  toString(): string;
  readonly length: number;
  at(index: number): T | undefined;
  concat<U>(other: readonly U[]): (T | U)[];
  entries(): Iterable<readonly [number, T]>;
  every(test: (item: T, index: number) => boolean): boolean;
  filter<S extends T>(test: (item: T, index: number) => item is S): S[];
  filter(test: (item: T, index: number) => boolean): T[];
  find(test: (item: T, index: number) => boolean): T | undefined;
  findIndex(test: (item: T, index: number) => boolean): number;
  flatMap<U>(make: (item: T, index: number) => readonly U[]): U[];
  forEach(use: (item: T, index: number) => void): void;
  includes(item: unknown): boolean;
  indexOf(item: unknown): number;
  join(between?: string): string;
  keys(): Iterable<number>;
  map<U>(make: (item: T, index: number) => U): U[];
  reduce<U>(step: (sum: U, item: T, index: number) => U, from: U): U;
  slice(from?: number, to?: number): T[];
  some(test: (item: T, index: number) => boolean): boolean;
  values(): Iterable<T>;
}
interface Array<T> extends ReadonlyArray<T> {
  pop(): T | undefined;
  push(...items: T[]): number;
  reverse(): T[];
  shift(): T | undefined;
  sort(order?: (a: T, b: T) => number): T[];
  splice(from: number, count?: number): T[];
  unshift(...items: T[]): number;
}
interface ArrayConstructor {
  from<T>(items: Iterable<T>): T[];
  isArray(value: unknown): value is readonly unknown[];
}
declare const Array: ArrayConstructor;

interface ReadonlyMap<K, out V> extends Iterable<readonly [K, V]> {
  readonly size: number;
  entries(): Iterable<readonly [K, V]>;
  forEach(use: (value: V, key: K) => void): void;
  get(key: K): V | undefined;
  has(key: K): boolean;
  keys(): Iterable<K>;
  values(): Iterable<V>;
}
interface Map<K, V> extends ReadonlyMap<K, V> {
  clear(): void;
  delete(key: K): boolean;
  set(key: K, value: V): Map<K, V>;
}
interface MapConstructor {
  new <K, V>(entries?: Iterable<readonly [K, V]>): Map<K, V>;
}
declare const Map: MapConstructor;

interface ReadonlySet<T> extends Iterable<T> {
  readonly size: number;
  forEach(use: (item: T) => void): void;
  has(item: T): boolean;
  values(): Iterable<T>;
}
interface Set<T> extends ReadonlySet<T> {
  add(item: T): Set<T>;
  clear(): void;
  delete(item: T): boolean;
}
interface SetConstructor {
  new <T>(items?: Iterable<T>): Set<T>;
}
declare const Set: SetConstructor;

interface RegExpMatch extends ReadonlyArray<string | undefined> {
  readonly index: number;
}
interface Uint8Array extends Iterable<number> {
  readonly byteLength: number;
  readonly length: number;
}

interface RegExp {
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
  endsWith(end: string): boolean;
  includes(part: string): boolean;
  indexOf(part: string, from?: number): number;
  lastIndexOf(part: string): number;
  padEnd(length: number, fill?: string): string;
  padStart(length: number, fill?: string): string;
  repeat(times: number): string;
  replace(what: string | RegExp, by: string): string;
  replace(what: string | RegExp, by: (match: string) => string): string;
  replaceAll(what: string | RegExp, by: string): string;
  slice(from?: number, to?: number): string;
  split(at: string): string[];
  startsWith(start: string): boolean;
  toLowerCase(): string;
  toString(): string;
  toUpperCase(): string;
  trim(): string;
}
interface StringConstructor {
  (value?: string | number | boolean | symbol | null | undefined): string;
  fromCharCode(...codes: number[]): string;
  fromCodePoint(...codes: number[]): string;
}
declare const String: StringConstructor;

interface Number {
  toFixed(digits?: number): string;
  toString(radix?: number): string;
}
interface NumberConstructor {
  (value?: string | number | boolean | null | undefined): number;
  isFinite(value: unknown): boolean;
  isInteger(value: unknown): boolean;
  isNaN(value: unknown): boolean;
}
declare const Number: NumberConstructor;
interface Boolean {
  toString(): string;
}

class Error {
  name: string = "Error";
  message: string;
  readonly stack?: string;
  readonly cause?: unknown;
  constructor(message: string = "", options?: { readonly cause?: unknown }) { this.message = message; }
}
class TypeError extends Error {}
class RangeError extends Error {}
class SyntaxError extends Error {}

interface Math {
  abs(x: number): number;
  ceil(x: number): number;
  floor(x: number): number;
  max(...values: number[]): number;
  min(...values: number[]): number;
  random(): number;
  round(x: number): number;
  sqrt(x: number): number;
  trunc(x: number): number;
}
declare const Math: Math;

interface JSON {
  parse(text: string): unknown;
  stringify(value: string | number | boolean | null): string;
  stringify(value: unknown): string | undefined;
}
declare const JSON: JSON;

interface ObjectConstructor {
  entries<T>(of: Readonly<Record<string, T>>): (readonly [string, T])[];
  entries(of: object): (readonly [string, unknown])[];
  keys(of: object): string[];
}
declare const Object: ObjectConstructor;

interface Console {
  error(...values: unknown[]): void;
  log(...values: unknown[]): void;
}
declare const console: Console;
interface Performance {
  now(): number;
}
declare const performance: Performance;

declare function decodeURIComponent(text: string): string;
declare function encodeURIComponent(text: string): string;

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
