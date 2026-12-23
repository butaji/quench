import Ajv from "ajv";
const schema = {type: "object", required: ["id", "name", "tags"], additionalProperties: false, properties: {
    id: {type: "integer", minimum: 1}, name: {type: "string", minLength: 2, maxLength: 20}, email: {type: "string", pattern: "^[^@]+@[^@]+$"},
    tags: {type: "array", items: {type: "string"}, uniqueItems: true}, address: {type: "object", properties: {city: {type: "string"}, zip: {type: "string", pattern: "^\\d{5}$"}}}}};
const check = new Ajv().compile(schema);
const rows = []; for (let i = 0; i < 200; i++) rows.push({id: i, name: "user" + i, email: i % 9 ? `u${i}@x.org` : "bad", tags: ["a", "b", "c" + i % 2], address: {city: "Oslo", zip: i % 7 ? "12345" : "12"}});
export default () => { let n = 0; for (const r of rows) if (check(r)) n++; return n; };
