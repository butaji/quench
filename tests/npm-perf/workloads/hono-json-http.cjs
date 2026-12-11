const { Hono } = require("hono");
const { serve } = require("@hono/node-server");
const { benchFramework, closer } = require("./lib/http.cjs");

benchFramework({ workload: "hono-json-http", package: "hono@4.13.16 + @hono/node-server@2.1.5" }, () => new Promise((resolve) => {
  const app = new Hono();
  app.get("/users/:id", (c) => c.json({ id: c.req.param("id"), name: `user-${c.req.param("id")}` }));
  app.post("/echo", async (c) => c.json(await c.req.json()));
  const server = serve({ fetch: app.fetch, port: 0, hostname: "127.0.0.1" },
    (info) => resolve({ port: info.port, close: closer(server) }));
}));
