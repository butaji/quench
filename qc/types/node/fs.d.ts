export interface Stats { readonly size: number; readonly mode: number; readonly mtimeMs: number; readonly ctimeMs: number; readonly atimeMs: number; readonly birthtimeMs: number; readonly mtime: Date; isFile(): boolean; isDirectory(): boolean; isSymbolicLink(): boolean }
export declare function readFileSync(path: string | URL): Buffer;
export declare function readFileSync(path: string | URL, encoding: "utf8" | "utf-8" | { readonly encoding: "utf8" | "utf-8" }): string;
export declare function writeFileSync(path: string | URL, data: string | Uint8Array, options?: "utf8" | "utf-8"): void;
export declare function appendFileSync(path: string | URL, data: string | Uint8Array): void;
export declare function existsSync(path: string | URL): boolean;
export declare function mkdirSync(path: string | URL, options?: { readonly recursive?: boolean; readonly mode?: number }): string | undefined;
export declare function rmSync(path: string | URL, options?: { readonly recursive?: boolean; readonly force?: boolean }): void;
export declare function unlinkSync(path: string | URL): void;
export declare function renameSync(from: string | URL, to: string | URL): void;
export declare function copyFileSync(from: string | URL, to: string | URL): void;
export declare function readdirSync(path: string | URL): string[];
export declare function statSync(path: string | URL): Stats;
export declare function lstatSync(path: string | URL): Stats;
export declare function realpathSync(path: string): string;
export declare function mkdtempSync(start: string): string;
