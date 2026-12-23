import { Hono } from "hono"; import { HTTP, drive, web } from "../drive.js";
const app = new Hono();
for (const { method, path, header, body, answer } of HTTP) app[method](path, async (c) => { if (header) c.header(...header); const v = answer(c.req.param(), c.req.query(), body && await c.req.json()); return body ? c.json(v) : c.text(v); });
drive(web((r) => app.fetch(r)));
