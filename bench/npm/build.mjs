// node build.mjs OUT: one self-contained classic script per case, the same bytes for every engine.
// The runtime has no require, sockets or timers, so node built-ins come from their npm ports and
// host.js and web.js fill in the web globals an engine lacks. Each bundle reads PASSES from the line run.py puts first.
import {build} from "esbuild";
import {readdirSync, readFileSync, mkdirSync} from "node:fs";
import {dirname, join} from "node:path";
import {fileURLToPath} from "node:url";
const here = dirname(fileURLToPath(import.meta.url)), out = process.argv[2];
mkdirSync(out, {recursive: true});
const host = readFileSync(join(here, "host.js"), "utf8"), web = readFileSync(join(here, "web.js"), "utf8");
const alias = {events: "events", stream: "readable-stream", buffer: "buffer/", path: "path-browserify", querystring: "querystring-es3", util: "util/"};
const ports = {name: "ports", setup(b) {
    b.onResolve({filter: /^(node:)?[a-z_0-9\/]+$/}, a => {
        if (a.pluginData === ports) return;
        const name = a.path.replace(/^node:/, "");
        if (name in alias && !a.importer.includes(`node_modules/${alias[name].replace(/\/$/, "")}/`)) return b.resolve(alias[name], {resolveDir: here, kind: a.kind, pluginData: ports});
        if (/^(http|https|http2|net|tls|fs|fs\/promises|os|crypto|zlib|dns|url|tty|assert|async_hooks|diagnostics_channel|child_process|worker_threads|cluster|module|vm|v8|perf_hooks|timers|timers\/promises|string_decoder|util\/types|stream\/web|stream\/promises|repl|inspector|readline|dgram|process|console)$/.test(name)) return {path: name, namespace: "port"};
    });
    b.onLoad({filter: /.*/, namespace: "port"}, a => ({resolveDir: here, contents: `module.exports = require(${JSON.stringify(join(here, "ports.cjs"))})[${JSON.stringify(a.path)}];`}));
}};
let bad = 0;
await Promise.all(["packages", "frameworks"].flatMap(dir => readdirSync(join(here, dir)).filter(f => f.endsWith(".mjs")).map(async f => {
    const name = f.slice(0, -4);
    try {
        await build({
            stdin: {contents: `import run from "./${dir}/${f}"; import {drive} from "./drive.mjs"; drive(run);`, resolveDir: here},
            bundle: true, format: "iife", platform: "browser", mainFields: ["main", "module"], conditions: ["default"],
            target: "esnext", banner: {js: dir === "frameworks" ? host + web : host}, inject: dir === "frameworks" ? [join(here, "buffer.mjs")] : [], define: {"process.env.NODE_ENV": '"production"', global: "globalThis"},
            plugins: [ports], logLevel: "silent", outfile: join(out, name + ".js"),
            external: ["@nestjs/microservices", "@nestjs/microservices/*", "@nestjs/websockets", "@nestjs/websockets/*", "class-transformer", "class-validator", "@fastify/static", "@fastify/view"],
        });
        console.log("built", name);
    } catch (e) { bad = 1; console.log("FAILED", name, (e.errors || [e]).slice(0, 4).map(x => (x.text || String(x)) + " " + (x.location?.file || "")).join(" | ")); }
})));
process.exit(bad);
