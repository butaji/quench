// The url package with the WHATWG classes of the host.
import * as old from "url/";
export const parse = old.parse, format = old.format, resolve = old.resolve, URL = globalThis.URL, URLSearchParams = globalThis.URLSearchParams;
export const fileURLToPath = (u) => String(u).replace("file://", ""), pathToFileURL = (p) => ({ href: "file://" + p });
export default { parse, format, resolve, URL, URLSearchParams, fileURLToPath, pathToFileURL };
