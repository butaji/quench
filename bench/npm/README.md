# npm packages and web frameworks

Quench against Bun and Node on ten packages and ten web frameworks, one fresh process per measurement.

```sh
npm ci --prefix bench/npm --ignore-scripts
target/release/qx build
python3 bench/npm/run.py            # about a minute, two cases at once
python3 bench/npm/run.py --alone    # one at a time, for numbers to publish
```

Every case must win on its own against the better of Bun and Node:

| Metric | Quench must achieve |
| --- | --- |
| Startup: whole process, loading the bundle only | < 0.75 × |
| Peak RSS: whole process, same fixed work | < 0.25 × |
| Speed: time per pass after the first | > 2 × |

## What is in it

The most downloaded packages and frameworks (npm, week before 23 December 2026) among those where speed matters.
Left out: brace-expansion (runs inside minimatch), iconv-lite (needs node's Buffer), bare routers (router, find-my-way)
and frameworks that need a build step (next, astro, sveltekit, nuxt).

## What it does not measure

- **No sockets.** Quench has no network, timers or `require`. Each case is one bundle, the same for every engine, and
  a framework gets request objects through its own entry point. HTTP parsing and TCP are not in the numbers.
- **Node built-ins are ports.** `ports.cjs` and the npm ports of events, stream and buffer run in every engine.
- **Web globals are filled in only where missing** (`host.js`, `web.js`), so Bun and Node use their native
  `Request`, `Response` and `URL` and Quench runs JavaScript ones.

The result of every pass is checked, and all three engines must agree, or the case has no numbers.
