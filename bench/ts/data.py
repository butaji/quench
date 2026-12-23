#!/usr/bin/env python3
"""Writes the inputs in data/. Same bytes every time: python3 data.py"""
import base64, datetime, hashlib, hmac, json, os, random
R = random.Random(20261223)
os.makedirs("data", exist_ok=True)
def text(name, s): open(f"data/{name}", "w").write(s)
def js(name, v): text(name, json.dumps(v, indent=1, ensure_ascii=False) + "\n")
def pick(xs): return R.choice(xs)

scopes = ["api", "auth", "billing", "web", "db", "cli"]
subjects = ["add retry to outgoing calls", "handle empty cursor", "drop legacy header", "cache the parsed config", "return 409 on duplicate email", "support ranges in filters", "avoid a copy per row", "log the request id"]
commits = [f"{pick(['feat','fix','perf','docs','chore','test','refactor'])}{pick(['','('+pick(scopes)+')','('+pick(scopes)+')'])}: {pick(subjects)}" for _ in range(34)]
commits += ["feat(api)!: remove v1 endpoints", "Fixed the build", "feature: add thing", "fix(API): Handle nulls.", "docs: describe every single configuration option of the new gateway in much more detail than before", "wip"]
text("commits.txt", "\n".join(commits) + "\n")

vs = lambda ma, n: sorted({f"{R.randrange(ma)}.{R.randrange(12)}.{R.randrange(9)}" for _ in range(n)})
pk = {n: vs(m, 30) for n, m in [("react", 20), ("zod", 4), ("vite", 7), ("typescript", 6), ("lodash", 5), ("express", 6), ("undici", 7), ("left-pad", 2)]}
js("semver.json", {"packages": pk, "wants": {"react": "^18.0.0", "zod": "~3.4.0 || ^2.0.0", "vite": ">=4.0.0 <6.0.0", "typescript": "^5.1.0", "lodash": "<=4.10.2", "express": "^4.0.0 || ^5.0.0", "undici": ">9.0.0", "left-pad": "^0.3.0"}})
text("app.env", '''# application
export PORT=8080
HOST=app.example.com
DB_USER=app
DB_PASS='p#ss${word}'
DATABASE_URL="postgres://${DB_USER}@db.internal:5432/app"
REDIS_URL=redis://cache:6379   # shared
LOG_LEVEL=info
DEBUG=yes
PUBLIC_URL="https://${HOST}/v2"
WORKERS=four
GREETING="hello\\nworld"
''')
text("project.toml", '''# workspace
name = "gateway"
version = "2.4.1"
edition = 2024
private = true

[scripts]
build = "tsc -p ."
test = "vitest run"

[server]
port = 8_080
timeouts = { connect = 1.5, read = 30, write = 30 }
hosts = ["a.example.com", "b.example.com"]

[server.tls]
enabled = false
versions = [1.2, 1.3]

[[targets]]
name = "edge"
regions = ["fra", "iad", "sin"]

[[targets]]
name = "node"
regions = []
[targets.limits]
memory = 512
''')
def deploy(name, image, replicas, extra):
    return f'''apiVersion: apps/v1
kind: Deployment
metadata:
  name: {name}
  labels:
    app: {name}
spec:
  replicas: {replicas}
  template:
    spec:
      containers:
      - name: {name}
        image: {image}
        ports:
        - containerPort: 8080
{extra}'''
full = '''        resources:
          limits:
            cpu: "1"
            memory: 512Mi
        readinessProbe:
          httpGet:
            path: /ready
            port: 8080
'''
text("deploy.yaml", "---\n".join([deploy("api", "registry.example.com/api:2.4.1", 3, full), deploy("web", "registry.example.com/web:latest", 2, full), deploy("worker", "worker:1.0.3", 1, "        securityContext:\n          privileged: true\n"),
  "apiVersion: v1\nkind: Service\nmetadata:\n  name: api\nspec:\n  ports:\n  - port: 80\n    targetPort: 8080\n"]))
schema = {"type": "object", "required": ["email", "plan", "seats"], "additionalProperties": False, "properties": {"email": {"type": "string", "pattern": "^[^@ ]+@[^@ ]+$", "maxLength": 80}, "plan": {"enum": ["free", "pro", "team"]}, "seats": {"type": "integer", "minimum": 1, "maximum": 500}, "tags": {"type": "array", "items": {"type": "string", "minLength": 2}}, "address": {"type": "object", "required": ["city"], "properties": {"city": {"type": "string"}, "zip": {"type": "string", "pattern": "^[0-9]{5}$"}}}}}
js("signup.json", {"schema": schema, "bodies": [{"email": "ada@example.com", "plan": "pro", "seats": 5, "tags": ["beta", "eu"], "address": {"city": "Paris", "zip": "75001"}}, {"email": "nope", "plan": "gold", "seats": 0}, {"email": "a@b.co", "seats": 2.5, "plan": "free", "tags": ["x", 4]}, {"email": 7, "plan": "team", "seats": 501, "admin": True, "address": {"zip": "7500"}}, [], {"email": "bo@example.com", "plan": "team", "seats": 40}]})
regions = ["north", "south", "east", "west", '"central, eu"']
text("sales.csv", "id,region,sku,units,price\n" + "".join(f'{i},{pick(regions)},"SKU ""{R.randrange(40):02d}""",{R.randrange(1, 9)},{R.randrange(199, 9999) / 100}\n' for i in range(150)))
text("page.md", '''# Getting started

Install the **gateway** and run it with `gateway --port 8080`. It reads *one* file & nothing else.
See the [guide](https://example.com/guide) for more.

## Configure

- a `name`
- **one** or more targets
- optional [limits](/limits)

1. write the file
2. run `gateway check`

```ts
const x: Array<number> = [1 < 2 ? 3 : 4];
```

> Changes apply at once.

### Next steps

Read about **limits**, *regions* and `targets`.
''' + "".join(f"\n## Option {i}\n\nSets **value {i}** of `opt{i}`, see [opt{i}](/opt/{i}).\n" for i in range(8)))
items = lambda n: [{"name": pick(["Lamp", "Desk <oak>", "Chair & cushion", "Shelf"]), "qty": R.randrange(1, 4), "price": f"{R.randrange(10, 300)}.00"} for _ in range(n)]
js("order-mail.json", {"template": "Hello {{user.name}},\n{{#items}}\n- {{qty}} x {{name}} at {{price}}\n{{/items}}\n{{#gift}}With a gift note: {{gift}}\n{{/gift}}{{^gift}}No gift note.\n{{/gift}}{{& footer}}\n", "orders": [{"user": {"name": n}, "items": items(k), "gift": g, "footer": "<hr>Thanks"} for n, k, g in [("Ada", 3, "Happy birthday"), ("Bo <b>", 1, ""), ("Chen", 5, False), ("Dee", 2, "For \"you\"")]]})
exts = ["ts", "js", "log", "map", "md", "env"]
files = [f"{pick(['src','dist','packages/a/dist','packages/b/src','docs','logs','node_modules/x'])}/{pick(['index','main','app','debug','keep'])}{i}.{pick(exts)}" for i in range(60)] + ["logs/keep.log", ".env", ".env.example", "build/out.js", "a/build/x.js"]
js("ignore.json", {"rules": ["# deps", "node_modules/", "dist/", "*.log", "!keep.log", "/build/", "**/*.map", ".env*", "!.env.example"], "files": files})
old = [f"  option_{i} = {R.randrange(100)}" for i in range(60)]; new = old[:]
new[5] = "  option_5 = 101"; del new[20:22]; new.insert(40, "  option_new = 1"); new[-1] = "  # end"
text("old.txt", "\n".join(old) + "\n"); text("new.txt", "\n".join(new) + "\n")
js("patch.json", {"doc": {"name": "edge", "limits": {"rps": 50, "burst": 100}, "regions": ["fra", "iad"], "a/b": 1}, "patches": [[{"op": "replace", "path": "/limits/rps", "value": 80}, {"op": "add", "path": "/regions/-", "value": "sin"}], [{"op": "test", "path": "/name", "value": "edge"}, {"op": "remove", "path": "/regions/0"}, {"op": "copy", "from": "/limits", "path": "/old"}], [{"op": "move", "from": "/a~1b", "path": "/ab"}], [{"op": "test", "path": "/name", "value": "node"}], [{"op": "remove", "path": "/limits/none"}]]})
js("codeowners.json", {"codeowners": "* @org/everyone\n*.md @org/docs\n/packages/api/ @org/api @ada\n/packages/web/ @org/web\nmigrations/ @org/dba  # reviewed by hand\n/infra @org/ops\n", "changed": ["README.md", "packages/api/src/index.ts", "packages/api/migrations/003.sql", "packages/web/app.tsx", "packages/web/docs/a.md", "infra/main.tf", "infra", "package.json", "tools/run.ts"] + [f"packages/{pick(['api','web','core'])}/src/f{i}.ts" for i in range(25)]})
lines = [f"const {pick(['limit','name','retries','mode'])}{i} = {pick(['3', 'true', chr(34) + 'eu-west-1' + chr(34), 'load(config)'])};" for i in range(90)]
fake = "".join(pick("ABCDEFGHJKLMNPQRSTUVWXYZ23456789") for _ in range(16)); fake2 = "".join(pick("abcdefghijkmnpqrstuvwxyzABCDEFGH123456789") for _ in range(36))
lines[12] = f'const id = "AKIA{fake}";'; lines[33] = f'apiSecret = "{fake2}"'; lines[50] = 'const db = "postgres://app:hunter2@db.internal/app";'; lines[71] = 'token: "aaaaaaaaaaaaaaaaaaaaaaaaaaaa"'
text("staged.txt", "\n".join(lines) + "\n")
js("queries.json", [{"table": "users"}, {"table": "users", "select": ["id", "users.email"], "where": ["id", "=", 7]}, {"table": "orders", "select": ["orders.id", "customers.name"], "join": [{"table": "customers", "on": ["orders.customer_id", "customers.id"]}], "where": {"and": [["orders.status", "in", ["paid", "sent"]], {"or": [["orders.total", ">", 100], ["customers.tier", "=", "pro"]]}, ["orders.deleted_at", "is", None]]}, "order": [["orders.created_at", "desc"]], "limit": 20}, {"table": "logs", "where": {"and": [["level", "!=", "debug"], ["message", "like", "%timeout%"]]}, "limit": 5}])
names = ["core", "types", "config", "db", "auth", "api", "web", "cli", "ui", "icons", "docs", "e2e", "worker", "mail"]
pkgs = {n: sorted(R.sample(names[:i], min(i, R.randrange(0, 4)))) for i, n in enumerate(names)}; pkgs.update({"x": ["y"], "y": ["x", "core"]})
js("workspace.json", {"packages": pkgs, "changed": ["config", "icons"]})
js("messages.json", {"messages": {"en": {"cart": "{name} has {n, plural, =0 {no items} one {# item} other {# items}} in the cart", "invite": "{gender, select, female {She} male {He} other {They}} invited {n, plural, one {a friend} other {# friends}} to {team}"}, "pl": {"cart": "{name} ma {n, plural, =0 {pusty koszyk} one {# produkt} few {# produkty} many {# produktów} other {# produktu}} w koszyku", "invite": "{team}: zaproszono {n, plural, one {# osobę} few {# osoby} other {# osób}}"}, "es": {"cart": "{name} tiene {n, plural, =0 {el carrito vacío} one {# artículo} other {# artículos}}", "invite": "Invitó a {n, plural, one {un amigo} other {# amigos}} a {team}"}}, "calls": [["cart", {"name": "Ada", "n": n}] for n in [0, 1, 3, 5, 22, 112]] + [["invite", {"gender": g, "n": n, "team": "Core"}] for g, n in [("female", 1), ("male", 4), ("x", 12)]]})
urls = ["GET /", "GET /users/42", "GET /users/me", "DELETE /users/42", "POST /users/42", "GET /orgs/acme/repos/site?page=3", "GET /orgs/acme/repos/a%20b", "GET /static/js/app/main.js", "GET /search?q=red+shoes&x=1", "GET /search", "GET /nope/x", "GET /orgs/acme"]
text("requests.txt", "\n".join(urls + [pick(urls) for _ in range(40)]) + "\n")
secret, now = "whsec_test_only", 1790000000; hooks = []
for i in range(5):
    body, ts = json.dumps({"event": pick(["order.paid", "order.sent"]), "id": i}), now - R.randrange(200) - (900 if i == 3 else 0)
    sig = hmac.new(secret.encode(), f"{ts}.{body}".encode(), hashlib.sha256).hexdigest(); hooks.append({"id": f"evt_{i}", "timestamp": ts, "body": body, "signature": sig if i != 2 else "0" + sig[1:-1] + "x"})
js("webhooks.json", {"secret": secret, "now": now, "hooks": hooks})
b64 = lambda v: base64.urlsafe_b64encode(json.dumps(v, ensure_ascii=False).encode()).decode().rstrip("=")
tok = lambda c, alg="HS256": f"{b64({'alg': alg, 'typ': 'JWT'})}.{b64(c)}.c2ln"; ok = {"iss": "https://id.example.com", "sub": "ada", "aud": ["api", "web"], "exp": now + 60, "scope": "read write"}
js("tokens.json", {"want": {"iss": "https://id.example.com", "aud": "api", "scope": "write", "now": now}, "tokens": [tok(ok), tok({**ok, "sub": "zoë"}), tok({**ok, "exp": now - 1}), tok({**ok, "aud": "cli"}), tok({**ok, "iss": "https://evil.example.com"}), tok(ok, "none"), tok({**ok, "scope": "read"}), tok({**ok, "nbf": now + 9}), "a.b", "e30.!!.x"]})
users = [{"id": f"u{i}", "country": pick(["DE", "FR", "US", "BR"]), "plan": pick(["free", "pro", "team"]), "version": R.randrange(1, 30)} for i in range(60)]
js("flags.json", {"flags": [{"key": "new-editor", "on": True, "salt": "s1", "rules": [{"when": [{"attr": "plan", "op": "in", "values": ["pro", "team"]}, {"attr": "version", "op": "gte", "values": [12]}], "rollout": 50}], "fallback": 5}, {"key": "eu-billing", "on": True, "salt": "s2", "rules": [{"when": [{"attr": "country", "op": "in", "values": ["DE", "FR"]}], "rollout": 100}], "fallback": 0}, {"key": "dark-mode", "on": True, "salt": "s3", "rules": [], "fallback": 30}, {"key": "old", "on": False, "salt": "s4", "rules": [], "fallback": 100}], "users": users})
t, rows = 0, []
for _ in range(250): t += R.randrange(0, 60); rows.append(f"{t},{pick(['key_a','key_a','key_a','key_a','key_b','key_c'])}")
text("trace.csv", "\n".join(rows) + "\n")
text("crontab.txt", "*/15 * * * * poll queue\n0 3 * * * back up\n30 9 * * 1-5 send digest\n0 0 1 */3 * close quarter\n5,35 8-18/2 * * 1 weekly report\n0 12 29 2 * leap day\n"[: -len("0 12 29 2 * leap day\n")])
js("invoices.json", [{"id": f"INV-{i:03d}", "currency": pick(["EUR", "USD"]), **pick([{}, {"discount": {"percent": 15}}, {"discount": {"cents": 2500}}]), "items": [{"sku": f"S{R.randrange(90)}", "qty": R.randrange(1, 12), "cents": R.randrange(99, 90000), "tax": pick("SSRZ")} for _ in range(R.randrange(1, 6))]} for i in range(15)])
js("carts.json", {"promos": [{"kind": "bogo", "sku": "SOCK"}, {"kind": "percent", "tag": "summer", "off": 20}, {"kind": "tier", "steps": [{"over": 10000, "off": 500}, {"over": 20000, "off": 1500}]}, {"kind": "ship", "over": 5000, "fee": 499}], "carts": {f"cart{i}": [{"sku": pick(["SOCK", "SHIRT", "HAT", "SHOE"]), "qty": R.randrange(1, 5), "price": R.randrange(500, 6000), "tags": pick([["summer"], [], ["summer", "new"]])} for _ in range(R.randrange(1, 5))] for i in range(15)}})
paths = ["/", "/api/items", "/api/items/7", "/login", "/static/app.js", "/health", "/api/search?q=a"]
text("access.log", "".join(f'10.0.{R.randrange(9)}.{R.randrange(250)} - - [23/Dec/2026:10:{R.randrange(60):02d}:00 +0000] "{pick(["GET", "GET", "POST"])} {pick(paths)} HTTP/1.1" {pick([200, 200, 200, 200, 304, 404, 500])} {R.randrange(90, 9000)} {R.randrange(1, 400)}\n' for _ in range(200)))
js("network.json", {"allow": [["10.0.0.0/8", "internal"], ["10.1.0.0/16", "vpn"], ["192.168.1.0/24", "office"], ["203.0.113.7/32", "partner"]], "addresses": ["10.2.3.4", "10.1.9.9", "192.168.1.77", "192.168.2.1", "203.0.113.7", "8.8.8.8", "300.1.1.1"] + [f"{pick([10, 192, 203])}.{pick([0, 1, 168])}.{R.randrange(3)}.{R.randrange(255)}" for _ in range(40)]})
land = ["https://shop.example.com/?utm_source=google&utm_medium=cpc&utm_campaign=winter+sale\thttps://www.google.com/", "https://shop.example.com/a?utm_medium=email&utm_campaign=news%2012\t", "https://shop.example.com/\thttps://www.google.de/search", "https://shop.example.com/b\thttps://t.co/x", "https://shop.example.com/", "https://shop.example.com/?gclid=1#top\t", "https://shop.example.com/\thttps://blog.example.org/post"]
text("landings.txt", "\n".join(land + [pick(land) for _ in range(80)]) + "\n")
js("comments.json", ["Hello <b>world</b>!", "<script>alert(1)</script>ok", "<a href=\"https://example.com\" onclick=\"x()\">link</a> and <a href=\"javascript:x()\">bad</a>", "<p>unclosed <em>tags", "1 < 2 && 3 > 2", "<div><ul><li>one<li>two</ul></div>", "<img src=x onerror=alert(1)>text", "<STYLE>p{}</STYLE><P>fine</P>", "a <br> b </i> c"] * 3)
text("query.graphql", '''# feed
query Feed($first: Int = 20, $after: String) {
  viewer { id name avatar(size: 64) { url } }
  feed: posts(first: $first, after: $after, order: [NEW, "top"]) {
    edges { cursor node { ...PostCard comments(first: 3) { nodes { author { name } body } } } }
    pageInfo { hasNextPage endCursor }
  }
}
fragment PostCard on Post { id title ... on LinkPost { url } ... on ImagePost { image { width height url } } }
mutation Like($id: ID!) { like(input: {postId: $id, kind: HEART}) { post { id likes } } }
''')
sheet = {f"A{i}": R.randrange(10, 500) for i in range(1, 13)} | {f"B{i}": R.randrange(1, 9) for i in range(1, 13)} | {f"C{i}": f"=A{i}*B{i}" for i in range(1, 13)}
sheet |= {"D1": "=SUM(C1:C12)", "D2": "=ROUND(AVG(A1:A12),2)", "D3": "=IF(D1>5000,D1*0.9,D1)", "D4": "=(MAX(A1:A12)-MIN(A1:A12))/2", "D5": "=D6+1", "D6": "=D5+1", "D7": "=-A1+SUM(B1:B3,10)"}
js("sheet.json", sheet)
js("order-events.json", [[f"o{R.randrange(25)}", pick(["place", "pay", "ship", "deliver", "place", "pay", "cancel", "refund"]), i] for i in range(180)])
acc = ["assets:bank", "income:sales", "expenses:rent", "expenses:tools", "liabilities:tax"]; led = []
for i in range(40):
    c = R.randrange(500, 90000); a, b = R.sample(acc, 2); led.append({"id": f"T{i}", "date": str(datetime.date(2026, 1, 1) + datetime.timedelta(i)), "entries": [{"account": a, "side": "debit", "cents": c}, {"account": b, "side": "credit", "cents": c + (1 if i == 9 else 0)}]})
led[20]["entries"] = [{"account": "assets:bank", "side": "debit", "cents": -5}, {"account": "income:sales", "side": "credit", "cents": -5}]
js("ledger.json", led)
js("customers.json", [{"id": i, "name": f"Customer {i}", "tier": pick(["free", "pro"]), "joined": f"202{R.randrange(6)}-03-01"} for i in range(40)])
js("orders.json", [{"id": 1000 + i, "customer": R.randrange(42), "at": f"2026-{R.randrange(1, 13):02d}-11T10:00:00Z", "lines": [{"sku": f"S{R.randrange(20)}", "qty": R.randrange(1, 5), "cents": R.randrange(100, 9000)} for _ in range(R.randrange(1, 4))]} for i in range(80)])
topic = ["gateway", "token", "limits", "region", "deploy", "cache", "schema", "retry", "queue", "webhook", "signature", "timeout", "worker", "route"]
js("docs.json", {"docs": [{"title": f"{pick(topic).title()} {pick(['guide', 'reference', 'errors'])}", "body": " ".join(pick(topic + ["the", "a", "with", "of", "to", "sets", "each", "when"]) for _ in range(40))} for _ in range(14)], "queries": ["webhook signature", "retry timeouts", "deploy a worker", "nothing here", "cache limits by region"]})
js("typos.json", {"commands": ["install", "init", "build", "deploy", "login", "logout", "logs", "publish", "run", "test", "upgrade", "whoami"], "typed": ["isntall", "biuld", "lgo", "deplyo", "tset", "pulbish", "frobnicate", "logn"]})
text("cache-trace.txt", "\n".join(f"user:{min(int(R.paretovariate(0.6)), 400)}" for _ in range(400)) + "\n")
js("drivers.json", {"drivers": [{"id": f"d{i}", "lat": round(-12.05 + R.uniform(-.08, .08), 5), "lon": round(-77.04 + R.uniform(-.08, .08), 5), "free": R.random() < .7, "rating": round(R.uniform(3.8, 5), 1)} for i in range(50)], "rides": [{"id": f"r{i}", "lat": round(-12.05 + R.uniform(-.08, .08), 5), "lon": round(-77.04 + R.uniform(-.08, .08), 5)} for i in range(10)]})
titles = ["Hello, World!", "Crème brûlée in 10 minutes", "Hello world", "Straße & Smørrebrød", "100% fun @ home", "???", "A very long title that goes on and on until it does not fit in a slug any more", "Łódź — a guide", "hello   WORLD"]
text("titles.txt", "\n".join(titles + [f"{pick(titles[:4])} part {i}" for i in range(25)]) + "\n")
js("bookings.json", [{"id": f"b{i}", "title": pick(["Haircut; short", "Yoga, level 2", "Consultation"]), "start": f"2026-0{R.randrange(1, 9)}-1{R.randrange(9)}T0{R.randrange(7, 9)}:30:00Z", "minutes": pick([30, 45, 90]), **pick([{}, {"where": "12 Main St, Springfield"}]), **pick([{}, {"note": "Please bring your own mat and arrive ten minutes early.\nParking is behind the house."}]), **pick([{}, {"repeat": {"every": "WEEKLY", "count": 6}}])} for i in range(12)])
js("signups.json", [{"email": " ada@example.com", "password": "correct horse 1", "country": "GB", "age": "36"}, {"email": "bo", "password": "short1", "country": "gb", "age": 9}, {"email": "chen@example.com", "password": "onlyletters", "country": "CN"}, "x", {"email": "dee@example.org", "password": "abcdefgh12", "country": "US", "age": ""}, {}] * 3)
js("tokens-design.json", {"tokens": {"palette": {"blue": "#1f5fbf", "ink": "#1b1f24", "paper": "#ffffff", "amber": "#f2a900", "red": "#c62828"}, "color": {"text": "{palette.ink}", "surface": "{palette.paper}", "primary": {"base": "{palette.blue}"}, "warn": {"base": "{palette.amber}"}, "danger": {"base": "{palette.red}"}}, "space": {"s": "4px", "m": "8px"}}, "pairs": [["color-text", "color-surface"], ["color-surface", "color-primary-base"], ["color-surface", "color-warn-base"], ["color-surface", "color-danger-base"]]})
text("site.css", '''/* base */
:root { --ink: #112233; --gap: 0.5rem; }
body { margin: 0px; color: #112233; font: 16px / 1.5 "Inter",  sans-serif; }
h1 , h2 > a { margin: 0px 0px 1em; color: #aabbcc; }
.card { padding: 0.75rem; border: 1px solid #dddddd; }
.panel { padding: 0.75rem; border: 1px solid #dddddd; }
@media (max-width: 600px) { .card { padding: 0.5rem; } .nav   .item { display: none; } }
@font-face { font-family: Inter; src: url(inter.woff2); }
.empty { }
''' + "".join(f".u-{i} {{ width: {i * 5}%; margin: 0px {i}px; color: #{i}{i}{i}{i}{i}{i}; }}\n" for i in range(1, 9)))
B = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
def vlq(n):
    n = (-n << 1) | 1 if n < 0 else n << 1; s = ""
    while True:
        d, n = n & 31, n >> 5; s += B[d | (32 if n else 0)]
        if not n: return s
def mapping():
    ps, pl, pc, pn, out = 0, 0, 0, 0, []
    for _ in range(8):
        segs, col = [], 0
        for _ in range(25):
            c, s, l, k = R.randrange(1, 30), R.randrange(4), R.randrange(300), R.randrange(60); f = vlq(c) + vlq(s - ps) + vlq(l - pl) + vlq(k - pc); ps, pl, pc = s, l, k
            if R.random() < .5: n = R.randrange(6); f += vlq(n - pn); pn = n
            segs.append(f)
        out.append(",".join(segs))
    return ";".join(out)
js("bundle.map.json", {"map": {"version": 3, "sources": ["src/api.ts", "src/cart.ts", "src/main.ts", "src/ui.ts"], "names": ["load", "render", "addItem", "total", "submit", "parse"], "mappings": mapping()}, "frames": [[R.randrange(1, 10), R.randrange(0, 400)] for _ in range(12)]})
def luhn(p):
    s = sum(sum(divmod(int(d) * (2 if i % 2 == 0 else 1), 10)) for i, d in enumerate(reversed(p))); return p + str(-s % 10)
def iban(cc, b): return cc + f"{98 - int(''.join(str(int(c, 36)) for c in b + cc + '00')) % 97:02d}" + b
dig = lambda n: "".join(pick("0123456789") for _ in range(n)); pay = []
for _ in range(9): pay += [luhn("4" + dig(14)), luhn("55" + dig(13)), "4" + dig(15), iban("DE", dig(18)), iban("NL", "ABNA" + dig(10)), "ES" + dig(22)]
text("payments.txt", "\n".join(" ".join(p[i:i + 4] for i in range(0, len(p), 4)) for p in pay + ["XX12 3456", "DE12"]) + "\n")
text("samples.txt", "".join(f"{pick(['GET', 'POST'])} {pick(['/items', '/login', '/search'])} {pick([200, 200, 500])} {R.randrange(1, 700)}\n" for _ in range(150)))
call = lambda i, n, a: {"id": f"call_{i}", "name": n, "arguments": a if isinstance(a, str) else json.dumps(a)}
js("tool-calls.json", [[call(1, "convert", {"value": 26.2, "from": "mi", "to": "km"}), call(2, "remember", {"key": "race", "text": "Run a marathon in April"})], [call(3, "recall", {"query": "marathon"}), call(4, "convert", {"value": "3", "from": "m", "to": "ft"}), call(5, "launch", {})], [call(6, "rank", {"items": ["red shoe", "blue shoe size 9", "hat"], "query": "blue shoe"}), call(7, "convert", "{bad"), call(8, "convert", {"value": 1, "from": "m", "to": "parsec"})]])
ev = lambda e, d: f"event: {e}\ndata: {json.dumps(d)}\n\n"; prose = "The gateway rejected the request because its token bucket was empty. Wait two seconds, then retry with the same idempotency key. If it fails again, raise the burst limit."
s = ev("start", {"index": 0}) + "".join(ev("delta", {"index": 0, "text": w + " "}) for w in prose.split()) + ev("start", {"index": 1, "name": "set_limit"}); arg = json.dumps({"key": "key_a", "burst": 40, "regions": ["fra", "iad"]})
text("stream.txt", s + "".join(ev("delta", {"index": 1, "text": arg[i:i + 6]}) for i in range(0, len(arg), 6)) + ev("stop", {}))
ref = lambda n: {"$ref": f"#/components/schemas/{n}"}
js("openapi.json", {"schemas": {"Status": {"type": "string", "enum": ["open", "paid", "void"]}, "Customer": {"type": "object", "required": ["id", "email"], "properties": {"id": {"type": "string"}, "email": {"type": "string", "description": "Lower case."}, "address": {"type": "object", "properties": {"city": {"type": "string"}, "zip-code": {"type": "string"}}}, "meta": {"type": "object", "additionalProperties": {"type": "string"}}}}, "Invoice": {"type": "object", "required": ["id", "status", "customer", "lines"], "properties": {"id": {"type": "string"}, "status": ref("Status"), "customer": ref("Customer"), "paidAt": {"type": "string", "nullable": True}, "lines": {"type": "array", "items": {"oneOf": [{"type": "string"}, {"type": "integer"}]}}}}, "Page": {"type": "array", "items": ref("Invoice")}}, "paths": {"/invoices": {"get": {"operationId": "listInvoices", "parameters": [{"name": "status", "in": "query", "schema": ref("Status")}, {"name": "limit", "in": "query", "schema": {"type": "integer"}}], "responses": {"200": ref("Page")}}, "post": {"operationId": "createInvoice", "requestBody": ref("Invoice"), "responses": {"201": ref("Invoice"), "422": {"type": "object"}}}}, "/invoices/{id}": {"get": {"operationId": "getInvoice", "parameters": [{"name": "id", "in": "path", "required": True, "schema": {"type": "string"}}], "responses": {"200": ref("Invoice"), "404": None}}, "delete": {"operationId": "voidInvoice", "parameters": [{"name": "id", "in": "path", "required": True, "schema": {"type": "string"}}], "responses": {"204": None}}}}})
