#!/usr/bin/env python3
"""Checks that a host gives the replies Next gives: same status, headers and body for random visitors, queries and every built file.
Usage: verify.py [quench|quench-aot|node-host|bun-host]   (needs an `npm run build` younger than 15 minutes: after that Next draws the product pages again, and the hosts do not)"""
import http.client, json, os, random, re, sys
from bench import HERE, commands, start, stop

# What the server and the connection decide, not the app.
CONNECTION = {"date", "connection", "keep-alive", "transfer-encoding", "content-length", "accept-ranges", "last-modified"}


def ask(conn, request_id, path, headers):
    conn.request("GET", path, None, headers)
    r = conn.getresponse()
    if r.status == 307:  # Next adds a cache key to the address of React data
        r.read()
        conn.request("GET", r.getheader("location"), None, headers)
        r = conn.getresponse()
    data = r.read().decode()
    ids = re.search(request_id, data)
    said = {}
    for k, v in r.getheaders():  # a header sent twice means its values joined (RFC 9110, 5.3)
        if k.lower() not in CONNECTION:
            said[k.lower()] = f"{said[k.lower()]}, {v}" if k.lower() in said else v
    return (r.status, *sorted(said.items())), data.replace(ids.group(1), "ID") if ids else data


def main():
    random.seed(7)
    name = sys.argv[1] if len(sys.argv) > 1 else "quench"
    site = json.load(open(os.path.join(HERE, ".next/quench.json")))
    servers = []
    try:
        for s, port in (("node", 3461), (name, 3462)):
            servers.append(start(commands()[s], port, ())[0])
        conns = [http.client.HTTPConnection("127.0.0.1", port, timeout=20) for port in (3461, 3462)]
        text = lambda n: "".join(random.choice("abcXYZ 019&<>\"'$\\/%+-") for _ in range(random.randrange(n)))
        q = lambda: "".join(random.choice(["lamp", "a", "%20", "+", "7", "%C3%A9", "%zz", "&", "=", "q", "light", "%26"]) for _ in range(random.randrange(5)))
        asks = [("/" + random.choice(["", "cart"]), {"accept-language": text(40).strip(), "cookie": "x=1; cart=" + ".".join(str(random.randrange(520)) for _ in range(random.randrange(60)))}) for _ in range(400)]
        asks += [(f"/api/search?q={q()}&limit={random.choice(['', '5', '-1', '1e1', 'x', '100', '1000'])}", {}) for _ in range(400)]
        asks += [(f"/api/products?from={random.randrange(-5, 520)}&size={random.randrange(-3, 130)}", {}) for _ in range(200)]
        asks += [(p, {}) for p in [*(f for f in site["files"] if " rsc" not in f), *site["dynamic"], "/nope", "/api/search", "/api/products"]]
        for key in site["files"]:
            path, _, segment = key.partition(" rsc")
            if path != key:
                asks.append((path, {"rsc": "1", **({"next-router-prefetch": "1", "next-router-segment-prefetch": segment[1:]} if segment else {})}))
        bad = 0
        for path, headers in asks:
            node, ours = (ask(c, site["requestId"], path, headers) for c in conns)
            if node != ours:
                bad += 1
                if bad <= 5:
                    at = next((i for i, (a, b) in enumerate(zip(node[1], ours[1])) if a != b), min(len(node[1]), len(ours[1])))
                    print(path[:80], headers, set(node[0]) ^ set(ours[0]), len(node[1]), len(ours[1]), repr(node[1][at - 30:at + 60]), repr(ours[1][at - 30:at + 60]))
        print(f"{name}: {len(asks) - bad} of {len(asks)} replies are Next's")
        sys.exit(bad > 0)
    finally:
        for s in servers:
            stop(s)


if __name__ == "__main__":
    main()
