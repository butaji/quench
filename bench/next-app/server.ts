// The app on Quench: `PORT=3000 quench bench/next-app/server.ts`, from any folder, after `npm run build`.
import { host } from "./lib/host.ts";
import { siteRecord } from "./lib/record.ts";

const root = Quench.env("APP_ROOT") ?? ".";
const read = (path: string): string => Quench.read(root + "/" + path);
const answer = host<string, string>(siteRecord(read(".next/quench.json")), { bytes: read, reply: (status, headers, body) => Quench.reply(status, headers, body) });
Quench.serve(Number(Quench.env("PORT") ?? "3000"), answer);
