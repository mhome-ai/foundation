import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import Ajv from "ajv";
import Ajv2020 from "ajv/dist/2020.js";
import addFormats from "ajv-formats";

import { PROTOCOL_PACKAGES } from "../protocol-packages.mjs";

const root = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../.."
);
const readJson = (file) => JSON.parse(fs.readFileSync(file, "utf8"));

function compiler(draft = "https://json-schema.org/draft/2020-12/schema") {
  const Constructor = draft === "http://json-schema.org/draft-07/schema#" ? Ajv : Ajv2020;
  const ajv = new Constructor({ allErrors: true, strict: true });
  addFormats(ajv);
  return ajv;
}

for (const [name, config] of Object.entries(PROTOCOL_PACKAGES)) {
  test(`${name} protocol schemas compile with strict consumer AJV settings`, () => {
    const compilers = new Map();
    const schemas = [...new Set(Object.values(config.schemas))].map((file) => ({
      file,
      schema: readJson(path.join(root, config.sharedFiles?.[file] ?? path.join(config.crateDir, file))),
    }));
    for (const { file, schema } of schemas) {
      if (!compilers.has(schema.$schema)) compilers.set(schema.$schema, compiler(schema.$schema));
      compilers.get(schema.$schema).addSchema(schema, file);
    }
    for (const { file, schema } of schemas) {
      assert.equal(typeof compilers.get(schema.$schema).getSchema(file), "function", file);
    }
  });
}

for (const name of ["artifactPut", "artifactResolve", "artifactUpload", "artifactImport"]) {
  test(`${name} accepts valid fixtures and rejects invalid fixtures in AJV`, () => {
    const config = PROTOCOL_PACKAGES.artifact;
    const validate = compiler().compile(
      readJson(path.join(root, config.crateDir, config.schemas[name]))
    );
    const fixtures = readJson(
      path.join(root, config.crateDir, config.fixtures[name])
    );
    for (const item of fixtures.valid) {
      assert.equal(
        validate(item.value),
        true,
        `${item.name}: ${JSON.stringify(validate.errors)}`
      );
    }
    for (const item of fixtures.invalid) {
      assert.equal(validate(item.value), false, item.name);
    }
  });
}

for (const name of ["artifactPut", "artifactResolve"]) {
  test(`${name} requires expiry only for temporary responses`, () => {
    const config = PROTOCOL_PACKAGES.artifact;
    const validate = compiler().compile(
      readJson(path.join(root, config.crateDir, config.schemas[name]))
    );
    const fixtures = readJson(
      path.join(root, config.crateDir, config.fixtures[name])
    );
    const response = fixtures.valid.find(
      ({ value }) => value.uri && value.kind
    ).value;
    const expiresAtUnixMs = 1900000000000;
    for (const identity of ["auto", "man"]) {
      for (const retention of ["std", "tmp"]) {
        const parts = response.uri.split("/");
        // Stored references end in retention/identity/resourceId/sha256/metadata.
        const start = parts.length - 5;
        parts[start] = retention;
        parts[start + 1] = identity;
        if (identity === "man") parts[start + 2] = "Caller-A";
        const value = { ...response, identity, retention, uri: parts.join("/") };
        delete value.expiresAtUnixMs;
        assert.equal(validate(value), retention === "std");
        assert.equal(validate({ ...value, expiresAtUnixMs }), retention === "tmp");
        assert.equal(validate({ ...value, expiresAtUnixMs: 0 }), false);
        assert.equal(validate({ ...value, identity: null }), false);
        assert.equal(validate({ ...value, retention: null }), false);
        assert.equal(validate({ ...value, lifecycle: "std" }), false);
      }
    }
  });
}


for (const name of [
  "artifactUploadStart",
  "artifactUploadReceipt",
  "artifactUploadComplete",
  "artifactUploadCancel",
  "artifactProxyRegister",
  "artifactSessionRenew",
  "artifactSessionClose",
]) {
  test(`${name} control messages match fixtures in AJV`, () => {
    const config = PROTOCOL_PACKAGES.artifact;
    const schema = readJson(path.join(root, config.crateDir, config.schemas[name]));
    const fixture = readJson(path.join(root, config.crateDir, config.fixtures[name]));
    const ajv = compiler();
    ajv.addSchema(schema);
    for (const [section, expected] of [["valid", true], ["invalid", false]]) {
      for (const item of fixture[section]) {
        const ref = item.definition === "root" ? schema.$id : `${schema.$id}#/$defs/${item.definition}`;
        const validate = ajv.getSchema(ref);
        assert.equal(validate(item.value), expected, `${item.name}: ${JSON.stringify(validate.errors)}`);
      }
    }
  });
}

for (const [name, key] of [["core", "interactionFlowNode"], ["appFacade", "interactionFlow"]]) {
  test(key + " validates the published flow and rejects obsolete wire fields", () => {
    const config = PROTOCOL_PACKAGES[name];
    const validate = compiler().compile(readJson(path.join(root, config.crateDir, config.schemas[key])));
    const flow = readJson(path.join(root, config.crateDir, config.fixtures[key]));
    const content = name === "core" ? flow.definitionResponse.definition.steps.credentials.content : flow.view.content;
    assert.equal(validate(flow), true, JSON.stringify(validate.errors));
    content.presentation.renderer = "typedForm";
    assert.equal(validate(flow), false);
    delete content.presentation.renderer;
    delete content.form.fields[0].required;
    assert.equal(validate(flow), false);
  });
}

test("password fields reject defaults and read-only values", () => {
  const config = PROTOCOL_PACKAGES.core;
  const schema = readJson(
    path.join(root, config.crateDir, config.schemas.interactionFlowNode)
  );
  const ajv = compiler();
  ajv.addSchema(schema);
  const validate = ajv.compile({ $ref: `${schema.$id}#/$defs/field` });
  const field = { var: "$password", valueType: "string", control: "password", required: true };
  assert.equal(validate(field), true);
  assert.equal(validate({ ...field, readOnly: false }), true);
  assert.equal(validate({ ...field, defaultValue: "secret" }), false);
  assert.equal(
    validate({ ...field, defaultValueRef: { root: "$secret" } }),
    false
  );
  assert.equal(validate({ ...field, readOnly: true }), false);
  assert.equal(
    validate({ ...field, control: "text", defaultValue: "visible" }),
    true
  );
});

test("facade approval fields follow the selected control mode", () => {
  const config = PROTOCOL_PACKAGES.appFacade;
  const validate = compiler().compile(
    readJson(path.join(root, config.crateDir, config.schemas.call))
  );
  const call = (mode, fields = {}) => ({
    control: { mode, ...fields },
    input: {},
  });
  for (const mode of ["direct", "prepare"]) {
    assert.equal(validate(call(mode)), true);
    assert.equal(validate(call(mode, { preparedActionId: "p" })), false);
    assert.equal(validate(call(mode, { approvalToken: "t" })), false);
  }
  assert.equal(
    validate(call("commit", { preparedActionId: "p", approvalToken: "t" })),
    true
  );
  assert.equal(validate(call("commit", { preparedActionId: "p" })), false);
  assert.equal(validate(call("reject", { preparedActionId: "p" })), true);
  assert.equal(
    validate(call("reject", { preparedActionId: "p", approvalToken: "t" })),
    false
  );
});

test("personal route updates only select a Space under strict AJV", () => {
  const config = PROTOCOL_PACKAGES.appFacade;
  const crate = path.join(root, config.crateDir);
  const validate = compiler().compile(readJson(path.join(crate, config.schemas.frame)));
  const frame = readJson(path.join(crate, "fixtures/route-update.request.json"));
  const { spaceId, ...route } = frame.body;
  const projections = { notificationEnabled: false };
  const accepts = (fields) => validate({ ...frame, body: { ...route, ...fields } });
  assert.equal(accepts({ spaceId }), true, JSON.stringify(validate.errors));
  assert.equal(accepts({ projections }), false);
  assert.equal(accepts({ spaceId, audience: "shared" }), false);
  assert.equal(accepts({ spaceId, notificationEnabled: false }), false);
  assert.equal(accepts({ spaceId: "" }), false);
  assert.equal(accepts({ spaceId: "office" }), true);
  assert.equal(accepts({ spaceId: "office", projections }), false);
  assert.equal(accepts({}), false);
  assert.equal(accepts({ spaceId: null }), false);
  assert.equal(accepts({ projections: null }), false);
});

test("Pod completion retains its client mode rules under strict AJV", () => {
  const config = PROTOCOL_PACKAGES.appFacade;
  const crate = path.join(root, config.crateDir);
  const ajv = compiler();
  ajv.addSchema(readJson(path.join(crate, config.schemas.podDiscovery)));
  const validate = ajv.compile(readJson(path.join(crate, config.schemas.podCommission)));
  const reprovisioned = readJson(path.join(crate, "fixtures/pod-commission.reprovision-completed.json"));
  assert.equal(validate(reprovisioned), true, JSON.stringify(validate.errors));
  assert.equal(validate({ ...reprovisioned, clientMode: "user" }), false);
  const completed = { ...reprovisioned, podId: "pod-1" };
  delete completed.mode;
  assert.equal(validate(completed), false, "enrollment needs a client mode");
  for (const clientMode of ["user", "space"]) {
    assert.equal(validate({ ...completed, clientMode }), true, JSON.stringify(validate.errors));
  }
  assert.equal(validate({ ...completed, clientMode: "invalid" }), false);
});

for (const part of ["input", "output", "metaInput", "metaOutput"]) {
  test(`entity presentation ${part} contract`, () => {
    const config = PROTOCOL_PACKAGES.appFacade;
    const schema = readJson(path.join(root, config.crateDir, config.schemas.entityPresentation));
    const ajv = compiler();
    ajv.addSchema(schema);
    const validate = ajv.compile({ $ref: schema.$id + `#/$defs/${part}` });
    const fixtures = readJson(path.join(root, config.crateDir, config.fixtures.entityPresentation))[part];
    for (const [kind, expected] of [["valid", true], ["invalid", false]]) {
      for (const value of fixtures[kind]) assert.equal(validate(value), expected, JSON.stringify(validate.errors));
    }
  });
}

for (const part of ["input", "output"]) {
  test(`integration presentation ${part} contract`, () => {
    const config = PROTOCOL_PACKAGES.appFacade;
    const schema = readJson(path.join(root, config.crateDir, config.schemas.integrationPresentation));
    const ajv = compiler();
    ajv.addSchema(readJson(path.join(root, config.crateDir, config.schemas.capabilityDescriptor)));
    ajv.addSchema(schema);
    const validate = ajv.compile({ $ref: schema.$id + `#/$defs/${part}` });
    const fixtures = readJson(path.join(root, config.crateDir, config.fixtures.integrationPresentation))[part];
    for (const [kind, expected] of [["valid", true], ["invalid", false]]) {
      for (const value of fixtures[kind]) assert.equal(validate(value), expected, JSON.stringify(validate.errors));
    }
  });
}

test("Space model settings shared corpus is strict and rejects credential leakage", () => {
  const base = path.join(root, "crates/app-facade-api");
  const schema = readJson(path.join(base, "schema/model.v1.schema.json"));
  const corpus = readJson(path.join(base, "fixtures/model.conformance.json"));
  for (const [group, expected] of [["valid", true], ["invalid", false]]) {
    for (const item of corpus[group]) {
      const validate = compiler().compile({ $defs: schema.$defs, $ref: `#/$defs/${item.type}` });
      assert.equal(validate(item.value), expected, JSON.stringify(validate.errors));
    }
  }
});


test("Node metadata v2 requires explicit source and rejects firmware Preview", () => {
  const validate=compiler().compile(readJson(path.join(root,"crates/core-api/schema/node-metadata.v2.schema.json")));
  const value={schemaVersion:"meow.node.metadata.v2",delivery:"host",nodeType:"garden",serviceId:"garden",serviceVersion:"1.0.0",
    source:{kind:"preview",manifest:"{}",hostProof:"signed-local-Host-proof"}};
  assert.equal(validate(value),true,JSON.stringify(validate.errors));
  assert.equal(validate({...value,delivery:"firmware"}),false);
  assert.equal(validate({...value,schemaVersion:"meow.node.metadata.v1"}),false);
  assert.equal(validate({...value,source:{...value.source,releaseManifest:{}}}),false);
  const published={kind:"published",releaseManifest:{schemaVersion:1,kind:"meow.plugin.manifest-bundle",manifest:"{}",signature:"signed"}};
  assert.equal(validate({...value,source:published}),true);
  assert.equal(validate({...value,source:{kind:"published",manifest:"{}",hostProof:"wrong fallback"}}),false);
});

test("Node BLE v1 conformance fixture passes strict AJV and enforces u16 manufacturerData keys", () => {
  const config = PROTOCOL_PACKAGES.core;
  const schema = readJson(path.join(root, config.crateDir, config.schemas.nodeBle));
  const fixture = readJson(path.join(root, config.crateDir, config.fixtures.nodeBle));
  const validate = compiler().compile(schema);
  assert.equal(validate(fixture), true, JSON.stringify(validate.errors));

  const validBoundary = structuredClone(fixture);
  validBoundary.scanResponse.result.data.candidates[0].manufacturerData = { "0": "00", "65535": "ff" };
  assert.equal(validate(validBoundary), true, JSON.stringify(validate.errors));

  const overflowKey = structuredClone(fixture);
  overflowKey.scanResponse.result.data.candidates[0].manufacturerData = { "65536": "00" };
  assert.equal(validate(overflowKey), false, "u16 overflow key 65536 must be rejected");

  const leadingZeroKey = structuredClone(fixture);
  leadingZeroKey.scanResponse.result.data.candidates[0].manufacturerData = { "01": "00" };
  assert.equal(validate(leadingZeroKey), false, "non-canonical key 01 must be rejected");

  const oversizeHex = structuredClone(fixture);
  oversizeHex.opRequests[1].payload.operation.value = "ab".repeat(513);
  assert.equal(validate(oversizeHex), false, "write value > 1024 hex chars must be rejected");

  const blankListenerId = structuredClone(fixture);
  blankListenerId.openRequest.payload.listenerId = " ";
  assert.equal(validate(blankListenerId), false, "blank listenerId must be rejected");

  const nonAsciiListenerId = structuredClone(fixture);
  nonAsciiListenerId.openRequest.payload.listenerId = "é".repeat(64);
  assert.equal(validate(nonAsciiListenerId), false, "non-ASCII multibyte listenerId must be rejected");

  const maxAsciiListenerId = structuredClone(fixture);
  maxAsciiListenerId.openRequest.payload.listenerId = "a".repeat(128);
  assert.equal(validate(maxAsciiListenerId), true, JSON.stringify(validate.errors));

  const overMaxAsciiListenerId = structuredClone(fixture);
  overMaxAsciiListenerId.openRequest.payload.listenerId = "a".repeat(129);
  assert.equal(validate(overMaxAsciiListenerId), false, "listenerId > 128 ASCII bytes must be rejected");
});

test("Node Thread v1 conformance fixture passes strict AJV and enforces dataset/secret boundaries", () => {
  const config = PROTOCOL_PACKAGES.core;
  const schema = readJson(path.join(root, config.crateDir, config.schemas.nodeThread));
  const fixture = readJson(path.join(root, config.crateDir, config.fixtures.nodeThread));
  const validate = compiler().compile(schema);
  assert.equal(validate(fixture), true, JSON.stringify(validate.errors));

  const leakedStatus = structuredClone(fixture);
  leakedStatus.statusResponse.result.data.operationalDatasetHex = "000300000f";
  assert.equal(validate(leakedStatus), false, "statusResponse must never allow operationalDatasetHex");

  const leakedRouterStatus = structuredClone(fixture);
  leakedRouterStatus.routerStatus.activeDatasetSummary.networkKey = "00112233445566778899aabbccddeeff";
  assert.equal(validate(leakedRouterStatus), false, "datasetSummary must never allow networkKey");

  const uppercaseDatasetResponse = structuredClone(fixture);
  uppercaseDatasetResponse.datasetResponse.result.data.operationalDatasetHex =
    uppercaseDatasetResponse.datasetResponse.result.data.operationalDatasetHex.toUpperCase();
  assert.equal(validate(uppercaseDatasetResponse), false, "datasetResponse must enforce canonical lowercase hex");

  const oversizeDataset = structuredClone(fixture);
  oversizeDataset.routerDatasetApplyRequest.activeDatasetHex = "aa".repeat(255);
  assert.equal(validate(oversizeDataset), false, "dataset > 254 bytes must be rejected");

  const invalidChannel = structuredClone(fixture);
  invalidChannel.statusResponse.result.data.network.channel = 27;
  assert.equal(validate(invalidChannel), false, "channel outside 11..=26 must be rejected");

  const zeroEpoch = structuredClone(fixture);
  zeroEpoch.routerDatasetApplyRequest.ownershipEpoch = 0;
  assert.equal(validate(zeroEpoch), false, "ownershipEpoch must be >= 1");
});

test("App Facade Thread v1 conformance fixture passes strict AJV and rejects secret leakage", () => {
  const config = PROTOCOL_PACKAGES.appFacade;
  const schema = readJson(path.join(root, config.crateDir, config.schemas.thread));
  const fixture = readJson(path.join(root, config.crateDir, config.fixtures.thread));
  const validate = compiler().compile(schema);
  assert.equal(validate(fixture), true, JSON.stringify(validate.errors));

  // Import accepts uppercase hex from external tools; export requires canonical lowercase hex.
  const uppercaseImport = structuredClone(fixture);
  uppercaseImport.importInput.operationalDatasetHex =
    uppercaseImport.importInput.operationalDatasetHex.toUpperCase();
  assert.equal(validate(uppercaseImport), true, JSON.stringify(validate.errors));

  const uppercaseExport = structuredClone(fixture);
  uppercaseExport.exportResult.operationalDatasetHex =
    uppercaseExport.exportResult.operationalDatasetHex.toUpperCase();
  assert.equal(validate(uppercaseExport), false, "exportResult must require canonical lowercase hex");

  const leakedStatus = structuredClone(fixture);
  leakedStatus.statusResult.network.pskc = "aabbccddeeff00112233445566778899";
  assert.equal(validate(leakedStatus), false, "statusResult must reject pskc");

  const unknownReconcileAction = structuredClone(fixture);
  unknownReconcileAction.reconcileInput.action = "wipeRouter";
  assert.equal(validate(unknownReconcileAction), false, "unknown reconcile action must be rejected");

  const blankRouterFilter = structuredClone(fixture);
  blankRouterFilter.diagnosticsInput.routerNodeId = "   ";
  assert.equal(validate(blankRouterFilter), false, "blank routerNodeId must be rejected");
});


test("Host provisioning ownership fields stay paired under strict AJV", () => {
  const config = PROTOCOL_PACKAGES.appFacade;
  const crate = path.join(root, config.crateDir);
  const ajv = compiler();
  for (const name of ["podDiscovery", "podCommission"]) {
    ajv.addSchema(readJson(path.join(crate, config.schemas[name])));
  }
  const validate = ajv.compile(readJson(path.join(crate, config.schemas.hostProvision)));
  const fixture = readJson(path.join(crate, "fixtures/host-provision.completed.json"));
  for (const outcome of ["onboarded", "wifiUpdated"]) {
    for (const [ownership, expected] of [
      [{}, true],
      [{ spaceId: "space-1" }, false],
      [{ hubId: "hub-1" }, false],
      [{ spaceId: "space-1", hubId: "hub-1" }, outcome === "onboarded"],
    ]) {
      const snapshot = structuredClone(fixture);
      snapshot.result = { ...snapshot.result, outcome, ...ownership };
      assert.equal(validate(snapshot), expected,
        `${outcome} ${JSON.stringify(ownership)}: ${JSON.stringify(validate.errors)}`);
    }
  }
});

test("integration display dictionaries preserve exact codes and reject invalid choices", () => {
  const load = name => readJson(path.join(root, "crates/app-facade-api/schema", name + ".v1.schema.json"));
  const schema = load("integration-presentation");
  const validate = compiler().addSchema(load("capability-descriptor")).addSchema(schema)
    .getSchema(schema.$id + "#/$defs/output");
  const data = { integrationId: "basic.device", integrationNames: {}, integrationIconUrls: {},
    fieldLabels: {}, typeNames: {}, twinNames: {}, typeKinds: {}, groupSupported: {}, capabilities: [] };
  assert.ok(validate(data));
  data.optionLabelRefs = { "state.device.response.mode": "provider.device#mode" };
  data.valueOptions = { "provider.device#mode": [{ value: "ecoPlus", title: "Eco +" }] };
  assert.ok(validate(data));
  assert.equal(validate({ ...data, optionLabelRefs: {} }), false);
  assert.equal(validate({ ...data, valueOptions: {} }), false);
  assert.equal(validate({ ...data, optionLabelRefs: { "state.device.response.mode": "" } }), false);
  for (const choices of [[], [{ value: 1, title: "A" }], [{ value: "a" }],
    [{ value: "ecoPlus", title: "Eco +", supported: true }]]) {
    assert.equal(validate({ ...data, valueOptions: { ref: choices } }), false);
  }
});

for (const key of ["modelOperations", "modelCatalog"]) {
  test(key + " published fixtures match the shared contract", () => {
    const config = PROTOCOL_PACKAGES.core;
    const load = file => readJson(path.join(root, config.sharedFiles[file] ?? path.join(config.crateDir, file)));
    const schema = load(config.schemas[key]);
    const cases = load(config.fixtures[key]);
    for (const group of ["valid", "invalid"]) {
      for (const item of cases[group]) {
        const typed = key === "modelOperations";
        const validate = compiler().compile(typed ? { ...schema, $ref: "#/$defs/" + item.type } : schema);
        assert.equal(validate(typed ? item.value : item), group === "valid", JSON.stringify(item));
      }
    }
  });
}
