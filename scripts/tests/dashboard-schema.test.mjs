import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import Ajv from "ajv";

test("Dashboard definitions resolve through their canonical schema IDs", () => {
  const load = name => JSON.parse(readFileSync(new URL(
    '../../crates/app-facade-api/schema/' + name + '.v1.schema.json', import.meta.url)));
  const layout = load("canvas-layout");
  const commands = load("dashboard-collection");
  const ajv = new Ajv({ strict: false }).addSchema(layout).addSchema(commands);
  const names = Object.keys(commands.definitions);
  assert.equal(names.length, 13);
  for (const name of names) {
    assert.equal(typeof ajv.getSchema(commands.$id + "#/definitions/" + name), "function", name);
  }
});

test("multi-room scopes require distinct tokens and exactly one scope shape", () => {
  const load = name => JSON.parse(readFileSync(new URL(
    '../../crates/app-facade-api/schema/' + name + '.v1.schema.json', import.meta.url)));
  const ajv = new Ajv({strict:false});
  const check = ajv.compile(load("canvas-layout").definitions.collectionScope);
  assert.ok(check({kind:"rooms",roomIds:["b","a"]}));
  assert.ok(check({kind:"rooms",roomIds:["a","💡".repeat(512)]}));
  for (const roomIds of [[],["a"],["a","a"],["a"," b"],["a","x\ny"],["x","a\tb"],["a","\ud800"],["x",1]]) {
    assert.equal(check({kind:"rooms",roomIds}),false);
  }
  assert.equal(check({kind:"room",roomIds:["a","b"]}),false);
});
