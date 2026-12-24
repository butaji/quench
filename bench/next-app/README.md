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
| first page, ms | 477 | 572 | 15 | 9 | 116 | 44 |
| peak MB after the first page | 94 | 94 | 12 | 12 | 73 | 42 |
| peak MB after the load | 284 | 268 | 53 | 19 | 108 | 75 |
| req/s `/` | 108 | 152 | 11897 | 14669 | 24673 | 27692 |
| req/s `/products` | 1430 | 1387 | 19048 | 20275 | 33481 | 40232 |
| req/s `/products/7` | 1919 | 1710 | 22250 | 35439 | 44597 | 30823 |
| req/s `/cart` | 135 | 202 | 14598 | 16134 | 26966 | 30412 |
| req/s `/api/products` | 915 | 1371 | 11351 | 13188 | 28860 | 34793 |
| req/s `/api/search` | 1026 | 1330 | 6567 | 6503 | 21310 | 24795 |

What this compares: the first two columns run Next's own server, the others run `server.ts`, a small host over the
same build. Most of the gain in requests is the host's. On the same host code Quench starts sooner and takes less
memory than Node and Bun, and mostly serves fewer requests
per second, up to 3.8 times fewer. One run each: a cell can move by a third from run to run (`/products/7` does).

What the host does not do: draw a page again after its lifetime (`/api/revalidate` answers 501), draw products that
were not built (51 to 500 answer 404), compress. Verify within a few minutes of a build: Next redraws, the host does not.
