// The app on Quench: `PORT=3000 quench bench/next-app/server.ts`, from any folder, after `npm run build`.
import { type Ask, host } from "./lib/host.ts";
import { type Headers, siteRecord } from "./lib/record.ts";

declare const Quench: {
  env(name: string): string | undefined;
  read(path: string): string;
  reply(status: number, headers: Headers, body: string): string;
  serve(port: number, handler: (ask: Ask) => string): never;
};

const root = Quench.env("APP_ROOT") ?? ".";
const read = (path: string): string => Quench.read(root + "/" + path);
const answer = host<string, string>(siteRecord(read(".next/quench.json")), { bytes: read, reply: Quench.reply });
Quench.serve(Number(Quench.env("PORT") ?? "3000"), answer);
