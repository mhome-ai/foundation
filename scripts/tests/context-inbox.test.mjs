import fs from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import Ajv from "ajv/dist/2020.js";

const root = new URL("../../crates/conversation-api/", import.meta.url);
const read = path => JSON.parse(fs.readFileSync(new URL(path, root), "utf8"));

test("Agent context corpus validates with strict consumer AJV and both schema entrypoints", () => {
  const execution = read("schema/execution/envelope.v2.schema.json");
  const context = read("schema/execution/context-inbox.v1.schema.json");
  const corpus = read("fixtures/context-inbox/conformance.json");
  for (const schema of [execution, context]) {
    const ajv = new Ajv({ strict: true, allErrors: true });
    ajv.addSchema(schema);
    for (const name of Object.keys(schema.$defs)) ajv.getSchema(`${schema.$id}#/$defs/${name}`);
    for (const [group, expected] of [["valid", true], ["invalid", false]]) {
      for (const item of corpus[group]) {
        if (!(item.definition in schema.$defs)) continue;
        const validate = ajv.getSchema(`${schema.$id}#/$defs/${item.definition}`);
        assert.equal(validate(item.value), expected, `${item.name}: ${JSON.stringify(validate.errors)}`);
      }
    }
  }
  for (const [name, definition] of Object.entries(context.$defs)) {
    assert.deepEqual(execution.$defs[name], definition, name);
  }
});

test("runtime model context has a text-only canonical role distinct from user input", () => {
  const schema = JSON.parse(fs.readFileSync(new URL("../../crates/llm-api/schema/message.v1.schema.json", import.meta.url)));
  const validate = new Ajv({ strict: true }).compile(schema);
  const message = {role:"context", content:[{type:"text", text:"Home: New York"}]};
  assert.equal(validate(message), true);
  for (const value of [
    {...message, content:[]},
    {...message, content:[{type:"text", text:" "}]},
    {...message, content:[{type:"tool_result", call_id:"fake", result:{}, is_error:false}]},
    {...message, continuation:{format:"private", compatibility_key:"key", payload:{}}},
  ]) assert.equal(validate(value), false);
});

test("shared continuation corpus agrees with strict AJV at both schema entrypoints", () => {
  const canonical = JSON.parse(fs.readFileSync(new URL("../../crates/llm-api/schema/message.v1.schema.json", import.meta.url)));
  const execution = read("schema/execution/envelope.v2.schema.json");
  const corpus = read("fixtures/llm-continuation/conformance.json");
  for (const schema of [canonical, execution]) {
    const ajv = new Ajv({strict:true, allErrors:true});
    ajv.addSchema(schema);
    const validate = ajv.getSchema(`${schema.$id}#/$defs/message`);
    for (const [group, expected] of [["valid", true], ["invalid", false]]) {
      for (const item of corpus[group]) {
        assert.equal(validate(item.value), item.schemaValid ?? expected, `${item.name}: ${JSON.stringify(validate.errors)}`);
      }
    }
  }
});
