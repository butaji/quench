// The app without Next's server, the same file on every engine, after `npm run build`:
// `PORT=3000 quench server.ts`, `node --experimental-strip-types server.ts` or `bun server.ts`; APP_ROOT names this folder when it is not the current one.
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { env } from "node:process";
import { host } from "./lib/host.ts";
import { siteRecord } from "./lib/record.ts";

const root = env.APP_ROOT ?? ".";
const answer = host(siteRecord(readFileSync(root + "/.next/quench.json", "utf8")), (path) => readFileSync(root + "/" + path));
createServer((request, response) => {
  let body = "";
  request.setEncoding("utf8");
  request.on("data", (part: string) => { body += part; });
  request.on("end", () => {
    const reply = answer({ method: request.method ?? "GET", url: request.url ?? "/", headers: request.headers, body });
    response.statusCode = reply.status;
    for (const [name, value] of reply.headers) response.setHeader(name, value);
    response.end(reply.body);
  });
}).listen(Number(env.PORT ?? "3000"));
