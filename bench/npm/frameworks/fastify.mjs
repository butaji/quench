import fastify from "fastify";
import {node} from "../serve.mjs";
const app = fastify();
app.addHook("onRequest", (req, reply, done) => { reply.header("x-bench", "1"); done(); });
app.get("/", (req, reply) => { reply.send("hello"); });
app.get("/users/:id", (req, reply) => { reply.send({id: req.params.id, q: req.query.q ?? null}); });
app.post("/echo", (req, reply) => { reply.send(req.body); });
const ready = app.ready();
export default node((q, s) => app.routing(q, s), ready);
