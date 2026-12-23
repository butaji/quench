import express from "express"; import { HTTP, drive, node } from "../drive.js";
const app = express(); app.disable("etag");
for (const { method, path, header, body, answer } of HTTP) app[method](path, ...(body ? [express.json()] : []), (q, s) => { if (header) s.set(...header); s.send(answer(q.params, q.query, q.body)); });
drive(node(app));
