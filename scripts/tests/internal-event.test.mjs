import fs from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import Ajv from "ajv/dist/2020.js";

const root = new URL("../../crates/core-api/", import.meta.url);
const read = path => JSON.parse(fs.readFileSync(new URL(path, root), "utf8"));

test("internal events share a closed conformance corpus across consumers", () => {
  const validate = new Ajv({ strict: true, allErrors: true }).compile(read("schema/internal-event.v1.schema.json"));
  const corpus = read("fixtures/internal-event.conformance.json");
  for (const [group, expected] of [["valid", true], ["invalid", false], ["binding_invalid", true]]) {
    for (const item of corpus[group]) {
      assert.equal(validate(item.value), expected, `${item.name}: ${JSON.stringify(validate.errors)}`);
    }
  }
});
