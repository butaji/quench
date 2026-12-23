// The same host on node:http, to compare engines on the same code: Node and Bun both run it.
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { host } from "./lib/host.ts";
import { type Headers, siteRecord } from "./lib/record.ts";

interface Reply {
  readonly status: number;
  readonly headers: Headers;
  readonly body: string | Buffer;
}

const read = (path: string): Buffer => readFileSync(new URL(path, import.meta.url));
const answer = host<Buffer, Reply>(siteRecord(read(".next/quench.json").toString()), {
  bytes: read,
  reply: (status, headers, body) => ({ status, headers: status === 304 ? headers : { ...headers, "Content-Length": String(Buffer.byteLength(body)) }, body }),
});
createServer((request, response) => {
  let body = "";
  request.setEncoding("utf8");
  request.on("data", (part: string) => { body += part; });
  request.on("end", () => {
    const header = (name: string): string | undefined => request.headers[name]?.toString();
    const reply = answer({ method: request.method ?? "GET", url: request.url ?? "/", body, header });
    response.writeHead(reply.status, reply.headers);
    response.end(request.method === "HEAD" ? undefined : reply.body);
  });
}).listen(Number(process.env.PORT ?? "3000"));
