# The reference Next.js app

A shop in TypeScript on Next 16: partial prerendering, cached components with tags and lifetimes, streamed holes,
server actions, route handlers, image and script loading, the React compiler. `npm run build` builds it with Next and
records what Next serves in `.next/quench.json`; `server.ts` serves that build.

```
npm install && npm run build
../../target/quench server.ts      # from source
npm run aot && .next/quench-app    # one binary
python3 verify.py quench           # 1284 random requests: are status, headers and body the ones Next gives?
python3 bench.py                   # the table below
```

One pinned core, 24 December 2026, `bench.py --seconds 4`:

| | Next on Node | Next on Bun | Quench | Quench, one binary | `server.ts` on Node | `server.ts` on Bun |
|---|---|---|---|---|---|---|
| first page, ms | 495 | 540 | 13 | 9 | 118 | 43 |
| peak MB after the first page | 95 | 94 | 12 | 12 | 73 | 42 |
| peak MB after the load | 293 | 273 | 55 | 16 | 108 | 74 |
| req/s `/` | 100 | 152 | 13498 | 14499 | 22032 | 26232 |
| req/s `/products` | 1371 | 1456 | 24080 | 23453 | 33364 | 42824 |
| req/s `/products/7` | 1662 | 1646 | 38395 | 31431 | 39523 | 45201 |
| req/s `/cart` | 117 | 167 | 17516 | 15280 | 26901 | 28955 |
| req/s `/api/products` | 871 | 1390 | 11407 | 12746 | 32037 | 33555 |
| req/s `/api/search` | 1055 | 1316 | 5735 | 7109 | 20694 | 25170 |

What this compares: the first two columns run Next's own server, the others run `server.ts`, a small host over the
same build. Most of the gain in requests is the host's. On the same host code Quench starts sooner and takes less
memory than Node and Bun, and serves fewer requests per second: from about Node's rate on `/products/7` to 4.4 times
fewer than Bun on `/api/search`. One run each: a cell can move by a third from run to run.

A limit: of the 23 microseconds of processor time Bun takes for `/products`, 14 are the kernel's, for one receive and
one send. Twice that rate would leave less than the kernel's part alone, so no engine reaches it with these calls.

What the host does not do: draw a page again after its lifetime (`/api/revalidate` answers 501), draw products that
were not built (51 to 500 answer 404), compress. Verify within a few minutes of a build: Next redraws, the host does not.
