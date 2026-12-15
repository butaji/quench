const dc = require('diagnostics_channel');
const http = require('http');
const seen = [];
let starts = 0;
function start(message, name) {
  seen.push(['start', Object.keys(message).join(), name, this === undefined || this === globalThis,
    message.request instanceof http.IncomingMessage, message.response.req === message.request,
    message.server === server]);
  if (++starts === 2) dc.unsubscribe('http.server.request.start', start);
}
dc.subscribe('http.server.request.start', start);
const server = http.createServer(function (request, response) {
  seen.push(['request', this === server, arguments.length, request.method, request.url,
    response.statusCode, response.req === request]);
  response.end('ok');
});
server.listen(0, async () => {
  const { port } = server.address();
  for (const path of ['/a', '/b?c=1', '/d']) {
    await new Promise((done) => http.get({ port, path }, (response) => {
      response.resume();
      response.on('end', done);
    }));
  }
  console.log(JSON.stringify(seen));
  server.close();
});
