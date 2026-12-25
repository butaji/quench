// order service: a typed state machine over events | data/order-events.json
"use sound";
import { readFileSync } from "node:fs";

type State = "cart" | "placed" | "paid" | "shipped" | "delivered" | "cancelled" | "refunded";
type Event = "place" | "pay" | "ship" | "deliver" | "cancel" | "refund";
const NEXT: { [S in State]: Partial<Record<Event, State>> } = {
  cart: { place: "placed", cancel: "cancelled" }, placed: { pay: "paid", cancel: "cancelled" }, paid: { ship: "shipped", refund: "refunded" },
  shipped: { deliver: "delivered" }, delivered: { refund: "refunded" }, cancelled: {}, refunded: {},
};
class Order {
  state: State = "cart"; readonly history: string[] = []; rejected = 0;
  constructor(readonly id: string) {}
  apply(e: Event, at: number): void { const to = NEXT[this.state][e]; if (!to) { this.rejected++; return; } this.history.push(`${this.state}>${to}@${at}`); this.state = to; }
}
function main(file: string): void {
  const orders = new Map<string, Order>();
  for (const [id, event, at] of JSON.parse(readFileSync(file, "utf8")) as [string, Event, number][]) { let o = orders.get(id); if (!o) orders.set(id, (o = new Order(id))); o.apply(event, at); }
  const by = new Map<State, number>();
  for (const o of orders.values()) { by.set(o.state, (by.get(o.state) ?? 0) + 1); if (o.rejected) console.log(`${o.id}: ${o.rejected} rejected, ${o.history.join(" ")}`); }
  console.log([...by].sort().map(([s, n]) => `${s}=${n}`).join(" "));
}
if (process.argv[2] === "--help") console.log("usage: order-workflow FILE"); else main(process.argv[2]!);
