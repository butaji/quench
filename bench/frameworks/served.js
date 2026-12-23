// The runtime's own node:http and timers, kept before host.js: for the apps that answer on a real port (build.mjs :PORT).
Object.assign(globalThis, globalThis.own.timers);
module.exports = globalThis.own.http;
