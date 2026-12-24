#!/usr/bin/env python3
"""Measures the built app on each server: time to the first page, peak memory of its processes, requests per second.
Usage: bench.py [--seconds N] [--quench PATH] [node bun quench quench-aot node-host bun-host]   (needs `npm run build`, wrk and, for quench-aot, `npm run aot`; one server runs at a time, on one core)
node and bun run Next's own server; the others run this app's server.ts over the same build, so those compare engines on the same code. quench-aot is server.ts compiled to one binary."""
import argparse, http.client, os, signal, statistics, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
PORT = 3457
ROUTES = ["/", "/products", "/products/7", "/cart", "/api/products?from=48&size=24", "/api/search?q=lamp&limit=20"]


def commands(quench=os.path.join(HERE, "../../target/quench")):
    standalone = os.path.join(HERE, ".next/standalone/server.js")
    strip = ["--experimental-strip-types", "--no-warnings"]
    return {"node": ["node", standalone], "bun": ["bun", standalone], "quench": [quench, "server.ts"], "quench-aot": [os.path.join(HERE, ".next/quench-app")], "node-host": ["node", *strip, "server.ts"], "bun-host": ["bun", "server.ts"]}


def get(path, port=PORT):
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    c.request("GET", path)
    r = c.getresponse()
    body = r.read()
    c.close()
    return r.status, body


def tree(pid):
    kids = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True).stdout.split()
    return [pid] + [p for k in kids for p in tree(int(k))]


def peak_mb(pid):
    """Peak resident memory (VmHWM) of the server and its children."""
    kb = 0
    for p in tree(pid):
        for line in open(f"/proc/{p}/status"):
            if line.startswith("VmHWM"):
                kb += int(line.split()[1])
    return kb / 1024


def start(cmd, port=PORT, pin=("taskset", "-c", "0")):
    env = dict(os.environ, PORT=str(port), HOSTNAME="127.0.0.1", NODE_ENV="production", NEXT_TELEMETRY_DISABLED="1")
    begun = time.perf_counter()
    p = subprocess.Popen([*pin, *cmd], env=env, cwd=HERE, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    while True:
        try:
            if get("/", port)[0] == 200:
                return p, (time.perf_counter() - begun) * 1000
        except OSError:
            pass
        if p.poll() is not None or time.perf_counter() - begun > 20:
            p.kill()
            sys.exit(f"{cmd[0]} did not serve /: {p.stderr.read().decode()[-500:]}")
        time.sleep(0.001)


def stop(p):
    p.send_signal(signal.SIGTERM)
    try:
        p.wait(5)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()


def load(path, seconds):
    out = subprocess.run(["taskset", "-c", "1-3", "wrk", "-t2", "-c32", f"-d{seconds}s", f"http://127.0.0.1:{PORT}{path}"], capture_output=True, text=True).stdout
    if "Non-2xx" in out or "Requests/sec" not in out:
        sys.exit(f"{path}: {out}")
    return float(out.split("Requests/sec:")[1].split()[0])


def measure(cmd, seconds):
    starts = []
    for _ in range(5):
        p, ms = start(cmd)
        starts.append(ms)
        stop(p)
    p, _ = start(cmd)
    idle = peak_mb(p.pid)
    for path in ROUTES:
        status, body = get(path)
        if status != 200 or not body:
            sys.exit(f"{cmd[0]} {path}: status {status}, {len(body)} bytes")
        load(path, 1)
    rates = [load(path, seconds) for path in ROUTES]
    row = (statistics.median(starts), idle, peak_mb(p.pid), rates)
    stop(p)
    return row


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--seconds", type=int, default=3)
    a.add_argument("--quench", default=commands.__defaults__[0])
    a.add_argument("servers", nargs="*", default=["node", "bun"])
    a = a.parse_args()
    cmds = commands(a.quench)
    print(f"{'':32}" + "".join(f"{s:>12}" for s in a.servers))
    rows = [measure(cmds[s], a.seconds) for s in a.servers]
    line = lambda name, xs, f: print(f"{name:32}" + "".join(f"{x:>12{f}}" for x in xs))
    line("first page, ms (median of 5)", [r[0] for r in rows], ".0f")
    line("peak MB after the first page", [r[1] for r in rows], ".0f")
    line("peak MB after the load", [r[2] for r in rows], ".0f")
    for i, path in enumerate(ROUTES):
        line("req/s " + path, [r[3][i] for r in rows], ".0f")


if __name__ == "__main__":
    main()
