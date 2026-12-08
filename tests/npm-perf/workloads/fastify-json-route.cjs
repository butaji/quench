const fastify = require("fastify");
const { benchFramework } = require("./lib/http.cjs");

benchFramework({ workload: "fastify-json-route", package: "fastify@5.12.5" }, async () => {
  const app = fastify({ logger: false });
  app.get("/users/:id", async (req) => ({ id: req.params.id, name: `user-${req.params.id}` }));
  app.post("/echo", async (req, reply) => reply.type("application/json").send(JSON.stringify(req.body)));
  await app.listen({ host: "127.0.0.1", port: 0 });
  return { port: app.server.address().port, close: () => app.close() };
});
