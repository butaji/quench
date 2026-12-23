import Koa from "koa"; import Router from "@koa/router"; import { bodyParser } from "@koa/bodyparser"; import { HTTP, drive, node } from "../drive.js";
const app = new Koa(), router = new Router();
for (const { method, path, header, body, answer } of HTTP) router[method](path, ...(body ? [bodyParser()] : []), (c) => { if (header) c.set(...header); c.body = answer(c.params, c.query, c.request.body); });
app.use(router.routes()); drive(node(app.callback()));
