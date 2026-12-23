import {Elysia} from "elysia";
import {web} from "../serve.mjs";
const app = new Elysia()
    .onRequest(({set}) => { set.headers["x-bench"] = "1"; })
    .get("/", () => "hello")
    .get("/users/:id", ({params, query}) => ({id: params.id, q: query.q ?? null}))
    .post("/echo", ({body}) => body);
export default web(r => app.handle(r));
