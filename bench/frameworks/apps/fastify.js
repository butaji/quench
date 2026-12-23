import fastify from "fastify"; import { HTTP, drive, node } from "../drive.js";
const app = fastify();
for (const { method, path, header, answer } of HTTP) app[method](path, (q, s) => { if (header) s.header(...header); s.send(answer(q.params, q.query, q.body)); });
app.ready(() => drive(node(app.routing)));
