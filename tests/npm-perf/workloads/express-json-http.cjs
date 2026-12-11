const express = require("express");
const { benchFramework, closer } = require("./lib/http.cjs");

benchFramework({ workload: "express-json-http", package: "express@5.2.1" }, () => new Promise((resolve) => {
  const app = express();
  app.use(express.json());
  app.get("/users/:id", (req, res) => res.json({ id: req.params.id, name: `user-${req.params.id}` }));
  app.post("/echo", (req, res) => res.json(req.body));
  const server = app.listen(0, "127.0.0.1", () => resolve({ port: server.address().port, close: closer(server) }));
}));
