export declare function randomUUID(): string;
export interface Hash { update(data: string | Uint8Array): Hash; digest(): Buffer; digest(coding: "hex" | "base64" | "base64url"): string }
export declare function createHash(name: string): Hash;
export declare function createHmac(name: string, key: string | Uint8Array): Hash;
export declare function randomBytes(size: number): Buffer;
export declare function randomInt(max: number): number;
export declare function randomInt(min: number, max: number): number;
export declare function timingSafeEqual(a: Uint8Array, b: Uint8Array): boolean;
