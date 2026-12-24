import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";

import Ajv2020 from "ajv/dist/2020.js";
import { PROTOCOL_PACKAGES } from "../protocol-packages.mjs";

function read(path) {
  return JSON.parse(fs.readFileSync(new URL("../../crates/artifact/" + path, import.meta.url)));
}

const ajv = new Ajv2020({ strict: true, validateFormats: false });
const schema = {};
for (const key of [
  "artifactProxyRegister", "artifactResolve", "artifactProxyMetadata",
  "artifactProxyRegisterMany", "artifactReadPrepare", "artifactReadCancel",
]) {
  schema[key] = read(PROTOCOL_PACKAGES.artifact.schemas[key]);
  ajv.addSchema(schema[key]);
}
const uri = read("fixtures/artifact-reference.conformance.json").valid
  .find((row) => row.name === "proxy-direct-bounded-image").uri;

test("bounded registration excludes incompatible policies, sizes and media types", () => {
  const check = ajv.getSchema(schema.artifactProxyRegisterMany.$id);
  const proxy = {
    source: "media", path: "/preview", variant: "thumb", policy: "direct",
    kind: "IMAGE", mimeType: "image/jpeg", sizeBytes: 2048,
  };
  const bounded = { maxBytes: 4096, mimeTypes: ["image/jpeg"] };
  assert.ok(check({ items: [{ proxy, bounded }] }), JSON.stringify(check.errors));
  assert.ok(check({ items: [{ proxy: { ...proxy, policy: "inline" } }] }));
  for (const item of [
    { proxy: { ...proxy, policy: "inline" }, bounded },
    { proxy: { ...proxy, sizeBytes: 1048577 }, bounded },
    { proxy: { ...proxy, kind: "VIDEO", mimeType: "video/mp4" }, bounded },
    { proxy, bounded: { ...bounded, mimeTypes: ["audio/mpeg"] } },
    { proxy, bounded: { ...bounded, mimeTypes: ["image/jpeg", "audio/mpeg"] } },
  ]) assert.equal(check({ items: [item] }), false);
  const problem = { code: "NOT_FOUND" };
  assert.ok(check({ items: [{ uri }, { problem }] }));
  assert.equal(check({ items: [{ uri, problem }] }), false);
  const metadata = ajv.getSchema(schema.artifactProxyMetadata.$id);
  const valid = JSON.parse(Buffer.from(uri.split("/").at(-1), "base64url").toString());
  assert.ok(metadata(valid), JSON.stringify(metadata.errors));
  assert.equal(metadata({ ...valid, b: { ...bounded, mimeTypes: ["audio/mpeg"] } }), false);
});

test("read requests require complete references and canonical cancellation ids", () => {
  const prepare = ajv.getSchema(schema.artifactReadPrepare.$id);
  assert.ok(prepare({ uris: [uri] }), JSON.stringify(prepare.errors));
  for (const bad of [uri.split("direct/")[0] + "direct/", uri.replace("/direct/", "/inline/"), uri.replace("/scope/", "//")]) {
    assert.equal(prepare({ uris: [bad] }), false);
  }
  const cancel = ajv.getSchema(schema.artifactReadCancel.$id);
  const id = "read_EREREREREREREREREREREQ_31";
  assert.ok(cancel({ ids: [id] }));
  for (const ids of [[], Array(33).fill(id), [id.replace("_31", "_32")], [id + "x"]]) {
    assert.equal(cancel({ ids }), false);
  }
});
