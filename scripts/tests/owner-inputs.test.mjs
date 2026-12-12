import fs from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import Ajv from "ajv/dist/2020.js";
import { PROTOCOL_PACKAGES } from "../protocol-packages.mjs";

test("published owner input corpus admits all five inputs and rejects retired sender context", () => {
  const root = new URL("../../crates/conversation-api/", import.meta.url);
  const descriptor = PROTOCOL_PACKAGES.conversation;
  const read = path => JSON.parse(fs.readFileSync(new URL(path, root), "utf8"));
  const validate = new Ajv({ strict: true, allErrors: true }).compile(read(descriptor.schemas.execution));
  const corpus = read(descriptor.fixtures.ownerInputs);
  assert.deepEqual(corpus.valid.map(item => item.name), ["enqueue", "submit-interaction", "live-steer", "resume-steer", "cancel"]);
  for (const [group, expected] of [["valid", true], ["invalid", false]]) {
    for (const item of corpus[group]) {
      assert.equal(validate(item.value), expected, `${item.name}: ${JSON.stringify(validate.errors)}`);
    }
  }
});
