// The host object of Quench. The checker reads it with lib.d.ts, a program checked by tsc names it in its tsconfig.
interface QuenchRequest {
  readonly method: string;
  readonly url: string;
  readonly body: string;
  header(name: string): string | undefined;
}
interface Quench {
  env(name: string): string | undefined;
  list(dir: string): string[];
  read(path: string): string;
  /** The text of an HTTP reply, for a handler to return. */
  reply(status: number, headers: Readonly<Record<string, string>>, body: string): string;
  serve(port: number, handler: (request: QuenchRequest) => string): never;
}
declare const Quench: Quench;
