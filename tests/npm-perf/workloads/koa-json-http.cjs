const Koa = require("koa");
const { benchFramework, closer } = require("./lib/http.cjs");

const readJson = (req) => new Promise((resolve, reject) => {
  let text = "";
  req.setEncoding("utf8");
  req.on("data", (chunk) => { text += chunk; });
  req.on("end", () => resolve(JSON.parse(text)));
  req.on("error", reject);
});

benchFramework({ workload: "koa-json-http", package: "koa@3.2.1" }, () => new Promise((resolve) => {
  const app = new Koa();
  app.use(async (ctx) => {
    const user = /^\/users\/([^/]+)$/.exec(ctx.path);
    if (ctx.method === "GET" && user) ctx.body = { id: user[1], name: `user-${user[1]}` };
    else if (ctx.method === "POST" && ctx.path === "/echo") ctx.body = await readJson(ctx.req);
  });
  const server = app.listen(0, "127.0.0.1", () => resolve({ port: server.address().port, close: closer(server) }));
}));
