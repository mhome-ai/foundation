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
  assert.equal(names.length, 16);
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

test("device matches use canonical roles and distinct entity views", () => {
  const schema = JSON.parse(readFileSync(new URL(
    "../../crates/app-facade-api/schema/dashboard-collection.v1.schema.json", import.meta.url)));
  // Draft 7 uniqueItems compares entire objects. Register the property-level
  // vocabulary too, so changing a role cannot hide a repeated view.
  const ajv = new Ajv({strict:false}).addKeyword({
    keyword: "uniqueItemProperties", type: "array", schemaType: "array",
    validate: (keys, rows) => keys.every(key => new Set(rows.map(r => r?.[key])).size === rows.length)
  }).addSchema(schema);
  for (const name of ["collectionDevice", "availableCollectionDevice"]) {
    const check = ajv.getSchema(schema.$id + "#/definitions/" + name);
    const device = {entityId:"e", name:"Lamp"};
    if (name === "availableCollectionDevice") device.excluded = false;
    const accepts = (role, blueprintId) => check({...device, matches:[
      {role:"lights", blueprintId:"basic.device.light"}, {role, blueprintId}
    ]});
    assert.ok(accepts("motion_2", "basic.device.motion"));
    for (const role of ["", "Motion", "a-b", "x\n"]) assert.ok(!accepts(role, "basic.device.motion"));
    for (const id of ["basic.device.light", "basic.device.collection", "basic.device.collection.lights",
      "basic.1dev.light", "basic.device", "basic.device.a b"]) assert.ok(!accepts("other", id));
  }
});
