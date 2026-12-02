import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import Ajv2020 from "ajv/dist/2020.js";

const read = file => JSON.parse(fs.readFileSync(new URL(`../../crates/core-api/${file}`, import.meta.url), "utf8"));
const validate = new Ajv2020({ strict: true, allErrors: true }).compile(read("schema/vacuum-map.v1.schema.json"));
const raster = () => read("fixtures/vacuum-map-raster.json");
const vector = () => read("fixtures/vacuum-map-vector.json");
const region = map => map.layers.find(layer => layer.kind === "regions").data.regions[0];

test("shared map files accept raster and vector providers with optional canonical cleaning names", () => {
  for (const map of [raster(), vector()]) {
    assert.equal(validate(map), true, JSON.stringify(validate.errors));
    delete region(map).areaName;
    assert.equal(validate(map), true, JSON.stringify(validate.errors));
  }
});

test("native area IDs and invalid name correspondences are not public cleaning selectors", () => {
  for (const mutate of [
    map => { region(map).areaId = "9"; },
    map => { region(map).areaName = ""; },
    map => { region(map).areaName = 9; },
    map => { map.coordinateSystem.unit = "cm"; },
    map => { delete map.frameId; },
    map => { map.schemaVersion = 2; },
  ]) {
    const map = raster(); mutate(map);
    assert.equal(validate(map), false);
  }
});

test("raster shapes enforce finite bounds, positive runs and valid occupancy values", () => {
  for (const mutate of [
    map => { map.grids[0].width = 4097; },
    map => { map.grids[0].resolutionM = 0; },
    map => { map.layers[0].data.runs = [[1, 0]]; },
    map => { map.layers[0].data.runs = [[4, 12]]; },
    map => { map.layers[1].data.runs = [[-1, 12]]; },
    map => { region(map).geometry.label = 0; },
  ]) {
    const map = raster(); mutate(map);
    assert.equal(validate(map), false);
  }
});

test("unknown extension layers remain inert JSON and known layer shapes stay strict", () => {
  const map = raster();
  map.layers.push({ id: "vendor", kind: "vendor.extra", data: { value: [1, 2] } });
  assert.equal(validate(map), true, JSON.stringify(validate.errors));
  map.layers.at(-1).kind = "occupancy";
  assert.equal(validate(map), false);
});

test("unavailable optional layers preserve scoped problems; empty does not masquerade as failure", () => {
  const map = raster();
  map.layerStatuses = [{ kind: "virtualWalls", availability: "unavailable", problem: { code: "TIMEOUT", message: "Provider read timed out" } }];
  assert.equal(validate(map), true, JSON.stringify(validate.errors));
  delete map.layerStatuses[0].problem;
  assert.equal(validate(map), false);
  map.layerStatuses[0].availability = "empty";
  assert.equal(validate(map), true, JSON.stringify(validate.errors));
});

test("schema conformance alone intentionally does not establish referential or geometric validity", () => {
  const map = raster();
  map.layers[0].data.runs = [[1, 1]];
  map.requiredLayerIds = ["missing"];
  assert.equal(validate(map), true, "Runtime semantic validators must reject these separately");
});
