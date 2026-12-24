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
  assert.ok(names.includes("collectionDefinitions"));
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

test("device matches use canonical roles and entity views under strict Draft-07", () => {
  const schema = JSON.parse(readFileSync(new URL(
    "../../crates/app-facade-api/schema/dashboard-collection.v1.schema.json", import.meta.url)));
  const layout = JSON.parse(readFileSync(new URL(
    "../../crates/app-facade-api/schema/canvas-layout.v1.schema.json", import.meta.url)));
  const ajv = new Ajv({ strict: true }).addSchema(layout).addSchema(schema);
  for (const name of ["collectionDevice", "availableCollectionDevice"]) {
    const check = ajv.getSchema(schema.$id + "#/definitions/" + name);
    const device = { entityId: "e", name: "Lamp" };
    if (name === "availableCollectionDevice") device.excluded = false;
    const accepts = (role, blueprintId) => check({ ...device, matches: [
      { role: "lights", blueprintId: "basic.device.light" }, { role, blueprintId }
    ] });
    assert.ok(accepts("motion_2", "basic.device.motionDetection"));
    assert.equal(check({ ...device, entityId: "", matches: [{ role: "lights", blueprintId: "basic.device.light" }] }), false);
    for (const role of ["", "Motion", "a-b", "x\n"]) assert.equal(accepts(role, "basic.device.motionDetection"), false);
    for (const id of ["basic.device.collection", "basic.device.collection.lights",
      "basic.1dev.light", "basic.device", "basic.device.a b"]) assert.equal(accepts("other", id), false);
    assert.equal(accepts("lights", "basic.device.light"), false);
  }
});

test("response-local definitions and empty optional command outcomes", () => {
  const load = path => JSON.parse(readFileSync(new URL("../../crates/app-facade-api/"+path, import.meta.url)));
  const schema = load("schema/dashboard-collection.v1.schema.json");
  const ajv = new Ajv({strict:false}).addSchema(load("schema/canvas-layout.v1.schema.json")).addSchema(schema);
  const check = name => ajv.getSchema(schema.$id + "#/definitions/" + name);
  const {blueprint, response} = load("fixtures/dashboard/collection-conformance.json").emptyOptionalRole;
  assert.ok(check("commandOutput")(response));
  assert.equal(check("commandOutput")({...response, outcome:"failed"}),false);
  const {blueprintId, ...definition} = blueprint;
  for (const name of ["collectionRecommendationsOutput","canvasContentCollections"]) {
    const value = {spaceId:"space", recommendations:[]};
    assert.ok(check(name)(value));
    assert.ok(check(name)({...value, collectionDefinitions:{[blueprintId]:definition}}));
    const accepts = collectionDefinitions => check(name)({...value, collectionDefinitions});
    assert.equal(accepts({"basic.device.light":definition}), false);
    assert.equal(accepts({}), false);
    const {inputs} = definition;
    assert.ok(accepts({[blueprintId]:{inputs, controls:[]}}));
    assert.equal(accepts({[blueprintId]:{inputs}}), false);
    assert.equal(accepts({[blueprintId]:{inputs, controls:null}}), false);
    const bounded = structuredClone(definition);
    bounded.inputs.lamps.cardinality.max = 3;
    assert.ok(accepts({[blueprintId]:bounded}));
    bounded.inputs.lamps.cardinality.max = null;
    assert.equal(accepts({[blueprintId]:bounded}), false);
  }
});

test("the staged control policy accounts for every precedence and write admission witness", () => {
  const load = name => JSON.parse(readFileSync(new URL("../../crates/app-facade-api/"+name, import.meta.url)));
  const entry = load("manifest/app-facade.v1.json").domains.dashboardCollection;
  const policy = load(entry.controlMatrix);
  const corpus = load(entry.conformance);
  assert.deepEqual(policy.selection, ["actionable","preferredPattern","catalogOrder"]);
  assert.equal(policy.commandAdmission, "visibleCapabilities");
  assert.equal(policy.discoveryAdmission, "capabilities");
  assert.deepEqual(Object.keys(policy.actions).sort(), corpus.commands.map(c => c.action).sort());
  for (const row of corpus.sameEntitySelection) {
    const rule = policy.actions[row.action];
    const eligible = row.views.filter(id => Object.hasOwn(rule.actionable,id));
    const selected = eligible.includes(rule.preferredPattern) ? rule.preferredPattern : eligible[0];
    assert.equal(selected,row.selected);
    assert.equal(row.otherReason,policy.redundantReason);
  }
  for (const row of corpus.commandAdmission) {
    const route = policy.actions[row.action].actionable[row.pattern];
    assert.ok(row.capabilities.includes(route.command));
    if (!row[policy.commandAdmission].includes(route.command)) {
      assert.equal(row.dispatch,false);
      assert.equal(row.reason,route.unsupportedReason);
    } else {
      assert.equal(row.action,"setCoverPosition");
      assert.ok(row[policy.discoveryAdmission].includes(route.discovery));
      const {supportedSettings, requiredSettings} = row.attributes ?? {};
      const known = Array.isArray(supportedSettings) && Array.isArray(requiredSettings);
      const axis = known && ["opening","tiltOpening"].find(key => supportedSettings.includes(key));
      const reason = !known ? "invalid_cover_limits"
        : !axis ? "cover_opening_unsupported"
        : requiredSettings.some(key => key !== axis) ? "required_settings_unmet"
        : undefined;
      assert.equal(row.dispatch, reason === undefined);
      assert.equal(row.reason, reason);
      if (row.axis) assert.equal(row.axis, axis);
    }
  }
});
