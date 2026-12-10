import fs from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import Ajv from "ajv/dist/2020.js";

const root = new URL("../../crates/conversation-api/", import.meta.url);
const read = path => JSON.parse(fs.readFileSync(new URL(path, root), "utf8"));

test("passive host Inbox corpus conforms under strict consumer AJV", () => {
  const schema = read("schema/execution/host-inbox.v1.schema.json");
  const ajv = new Ajv({ strict: true, allErrors: true });
  ajv.addSchema(schema);
  for (const type of Object.keys(schema.$defs)) {
    assert.ok(ajv.getSchema(`${schema.$id}#/$defs/${type}`));
  }
  const validate = ajv.getSchema(schema.$id);
  const corpus = read("fixtures/host-inbox/conformance.json");
  for (const [group, expected] of [["valid", true], ["invalid", false]]) {
    for (const item of corpus[group]) {
      assert.equal(validate(item.value), expected, `${item.name}: ${JSON.stringify(validate.errors)}`);
    }
  }
});
