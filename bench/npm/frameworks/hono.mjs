import {Hono} from "hono";
import {web} from "../serve.mjs";
const app = new Hono();
app.use("*", async (c, next) => { await next(); c.header("x-bench", "1"); });
app.get("/", c => c.text("hello"));
app.get("/users/:id", c => c.json({id: c.req.param("id"), q: c.req.query("q") ?? null}));
app.post("/echo", async c => c.json(await c.req.json()));
export default web(r => app.fetch(r));
