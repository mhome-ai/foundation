import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import Ajv from "ajv";

test("Dashboard definitions resolve through their canonical schema IDs", () => {
  const load = name => JSON.parse(readFileSync(new URL(
    '../../crates/app-facade-api/schema/' + name + '.v1.schema.json', import.meta.url)));
  const layout = load("canvas-layout");
  const commands = load("dashboard-composition");
  const ajv = new Ajv({ strict: false }).addSchema(layout).addSchema(commands);
  const names = Object.keys(commands.definitions);
  assert.equal(names.length, 13);
  for (const name of names) {
    assert.equal(typeof ajv.getSchema(commands.$id + "#/definitions/" + name), "function", name);
  }
});
