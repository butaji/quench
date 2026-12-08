// One keep-alive loopback client for the web framework workloads: every framework
// serves GET /users/:id and POST /echo, and the client checks each response body.
const http = require("node:http");
const { runAsync } = require("./bench.cjs");

const agent = new http.Agent({ keepAlive: true, maxSockets: 1 });
const echoBody = JSON.stringify({ label: "catalog-item", count: 3, tags: ["a", "b"] });

function send(port, method, path, body) {
  return new Promise((resolve, reject) => {
    const headers = body ? { "content-type": "application/json", "content-length": Buffer.byteLength(body) } : {};
    const request = http.request({ host: "127.0.0.1", port, method, path, agent, headers }, (response) => {
      let payload = "";
      response.setEncoding("utf8");
      response.on("data", (chunk) => { payload += chunk; });
      response.on("end", () => resolve({ status: response.statusCode, payload }));
    });
    request.on("error", reject);
    request.end(body);
  });
}

const expect = (response, payload) => {
  if (response.status !== 200 || response.payload !== payload) {
    throw new Error(`response mismatch: ${response.status} ${response.payload}`);
  }
  return payload.length;
};

// `listen(port 0)` resolves { port, close }.
exports.benchFramework = (record, listen) => (async () => {
  const server = await listen();
  try {
    await runAsync(record, async (index) => {
      const id = index & 63;
      const user = await send(server.port, "GET", `/users/${id}`);
      const echo = await send(server.port, "POST", "/echo", echoBody);
      return expect(user, `{"id":"${id}","name":"user-${id}"}`) + expect(echo, echoBody);
    });
  } finally {
    agent.destroy();
    await server.close();
  }
})().catch((error) => {
  console.error(error?.stack || error);
  process.exitCode = 1;
});

exports.closer = (server) => () => new Promise((resolve) => server.close(resolve));
