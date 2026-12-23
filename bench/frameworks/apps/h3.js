import { H3, getQuery, getRouterParams } from "h3"; import { HTTP, drive, web } from "../drive.js";
const app = new H3();
for (const { method, path, header, body, answer } of HTTP) app[method](path, async (e) => { if (header) e.res.headers.set(...header); return answer(getRouterParams(e), getQuery(e), body && await e.req.json()); });
drive(web((r) => app.fetch(r)));
