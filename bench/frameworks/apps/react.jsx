import React from "react"; import { renderToString } from "react-dom/server.browser"; import { drive } from "../drive.js";
const Row = ({ r, i }) => <tr className={i % 2 ? "odd" : "even"} style={{ color: "red", paddingTop: i }}><td>{r.id}</td><td><a href={"/p/" + r.id}>{r.name}</a></td><td>{r.price.toFixed(2)} &amp; up</td></tr>;
const App = ({ rows }) => { const [n] = React.useState(3); return <html><body><h1>Products {n}</h1><table><tbody>{rows.map((r, i) => <Row key={r.id} r={r} i={i} />)}</tbody></table></body></html>; };
const rows = Array.from({ length: 50 }, (_, i) => ({ id: i, name: "Item <" + i + ">", price: i * 1.25 }));
drive(async () => renderToString(<App rows={rows} />), [{ what: "ssr", right: (s) => s.length === 7171 && s.includes("Item &lt;49&gt;</a></td><td>61.25<!-- --> &amp; up") }]);
