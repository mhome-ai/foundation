import assert from "node:assert/strict";
import fs from "node:fs";
import { createHash, ECDH } from "node:crypto";
import test from "node:test";
import Ajv2020 from "ajv/dist/2020.js";

const root = new URL("../../crates/onboard-api/", import.meta.url);
const schema = JSON.parse(fs.readFileSync(new URL("schema/onboard.v1.schema.json", root)));
const cases = ["fixtures/conformance.json", "fixtures/authority.conformance.json",
  "fixtures/control.conformance.json", "fixtures/trust.conformance.json",
  "fixtures/admission.conformance.json", "fixtures/operation-results.json"]
  .flatMap(file => JSON.parse(fs.readFileSync(new URL(file, root))).cases);

test("onboarding validates the canonical corpus without business Integration fields", () => {
  const ajv = new Ajv2020({ strict: false, allErrors: true });
  for (const fixture of cases) {
    const validate = ajv.compile({ ...schema, $id: undefined, $ref: `#/$defs/${fixture.kind}` });
    assert.equal(validate(fixture.value), fixture.schemaValid ?? fixture.valid,
      `${fixture.name}: ${JSON.stringify(validate.errors)}`);
  }
});

test("public EC fixtures independently match RFC 7638 and the trust projection digest", () => {
  const hashParts = parts => {
    const hash = createHash("sha256");
    for (const part of parts) {
      const bytes = Buffer.from(String(part));
      const length = Buffer.alloc(4);
      length.writeUInt32BE(bytes.length);
      hash.update(length).update(bytes);
    }
    return hash.digest("hex");
  };
  const checkPoint = (point, expectedId) => {
    const bytes = Buffer.from(point, "hex");
    assert.deepEqual(ECDH.convertKey(bytes, "prime256v1"), bytes);
    const jwk = { crv: "P-256", kty: "EC",
      x: bytes.subarray(1, 33).toString("base64url"),
      y: bytes.subarray(33).toString("base64url") };
    assert.equal(createHash("sha256").update(JSON.stringify(jwk)).digest("base64url"), expectedId);
  };
  for (const fixture of cases.filter(c => c.valid)) {
    const value = fixture.value;
    if (fixture.kind === "publicDescription") {
      checkPoint(value.rootPublicPoint, value.product.identity.keyId);
    } else if (fixture.kind === "waveCandidateProof") {
      checkPoint(value.publicPoint, value.fact.candidateKeyId);
    } else if (["rootTransition", "signerManifest", "trustSnapshot"].includes(fixture.kind)) {
      for (const key of value.keys ?? [value.key]) {
        checkPoint("04" + Buffer.from(key.x, "base64url").toString("hex")
          + Buffer.from(key.y, "base64url").toString("hex"), key.kid);
      }
      if (fixture.kind === "trustSnapshot") {
        assert.deepEqual(value.keys.map(k => k.kid), value.keys.map(k => k.kid).sort());
        assert.equal(hashParts(["meow.onboard.business-keys.es256.v1", value.environment,
          value.keySetVersion, ...value.keys.flatMap(k => [k.kid, k.x, k.y])]), value.keySetDigest);
      }
    }
  }
});
