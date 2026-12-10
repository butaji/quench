const Ajv = require("ajv");
const { runSync } = require("./lib/bench.cjs");

const ajv = new Ajv({ allErrors: true });
const validate = ajv.compile({
  type: "object",
  required: ["id", "email", "items"],
  properties: {
    id: { type: "integer", minimum: 1 },
    email: { type: "string", pattern: "^[^@]+@[^@]+$" },
    items: { type: "array", maxItems: 10, items: {
      type: "object", required: ["sku", "qty"],
      properties: { sku: { type: "string", minLength: 1 }, qty: { type: "integer", minimum: 1 } },
    } },
    note: { type: "string" },
  },
  additionalProperties: false,
});
const valid = { id: 7, email: "a@b.c", items: [{ sku: "x", qty: 1 }, { sku: "y", qty: 4 }], note: "ok" };
const invalid = { id: 0, email: "nope", items: [{ sku: "", qty: 0 }], extra: true };

runSync({ workload: "ajv-validate", package: "ajv@8.20.0" }, () => {
  if (!validate(valid)) throw new Error("ajv rejected the valid document");
  if (validate(invalid)) throw new Error("ajv accepted the invalid document");
  return validate.errors.length;
});
