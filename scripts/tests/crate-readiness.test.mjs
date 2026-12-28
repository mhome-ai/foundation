import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import test from 'node:test';
import {dependencyRequirements, indexUrl, waitForCrates} from '../wait-for-crates.mjs';
import {registryPythonFixture} from './helpers/registry-python-fixture.mjs';

const name = 'mhome-core-api';
const version = '1.49.0';
const requirement = {name, version};
const entry = (overrides = {}) => ({name, vers: version, yanked: false, cksum: 'a'.repeat(64), ...overrides});
const response = (entries, status = 200) => new Response(entries.map((item) => JSON.stringify(item)).join('\n'), {status});
const fixture = (fetchImpl, timeoutMs = 30) => {
  let time = 0;
  const messages = [];
  return {
    messages,
    options: {fetchImpl, timeoutMs, intervalMs: 10, now: () => time, delay: async (ms) => { time += ms; }, log: (message) => messages.push(message)},
    elapsed: () => time,
  };
};

test('every Foundation workspace crate has a tag trigger and publisher route', () => {
  const workspace = readFileSync(new URL('../../Cargo.toml', import.meta.url), 'utf8');
  const workflow = readFileSync(new URL('../../.github/workflows/publish-crate.yml', import.meta.url), 'utf8');
  const publisher = readFileSync(new URL('../publish-tag.sh', import.meta.url), 'utf8');
  const members = workspace.match(/members\s*=\s*\[([^\]]+)\]/)[1];
  for (const [, directory] of members.matchAll(/"([^"]+)"/g)) {
    const manifest = readFileSync(new URL(`../../${directory}/Cargo.toml`, import.meta.url), 'utf8');
    const packageName = manifest.match(/^name\s*=\s*"([^"]+)"/m)[1];
    assert.ok(workflow.includes(`"${packageName}-v*"`), `${packageName} tag must trigger CI`);
    assert.ok(publisher.includes(`  ${packageName}-v*)`), `${packageName} tag must select a package`);
    assert.ok(publisher.includes(`manifest="${directory}/Cargo.toml"`));
  }
});

test('Cargo index paths follow the registry layout', () => {
  for (const [crate, suffix] of [['A', '1/a'], ['ab', '2/ab'], ['Abc', '3/a/abc'], [name, 'mh/om/mhome-core-api']]) {
    assert.equal(indexUrl(crate), `https://index.crates.io/${suffix}`);
  }
  assert.throws(() => indexUrl('../bad'), /Invalid crate/);
});

test('upload API success cannot release a consumer before its exact index version appears', async () => {
  const urls = [];
  let indexCalls = 0;
  const state = fixture(async (url, options) => {
    urls.push(url);
    if (url.startsWith('https://crates.io/api/')) return new Response('{}', {status: 200});
    assert.equal(url, indexUrl(name));
    assert.equal(options.headers['Cache-Control'], 'no-cache');
    indexCalls += 1;
    return response([entry({vers: indexCalls < 3 ? '1.48.0' : version})]);
  });
  await waitForCrates([requirement], state.options);
  assert.equal(indexCalls, 3);
  assert.equal(state.elapsed(), 20);
  assert.equal(urls.some((url) => url.includes('/api/')), false);
  assert.match(state.messages.at(-1), /Cargo index ready/);
});

test('large index reads have a minute per request, capped by the remaining deadline', async (t) => {
  const limits = [];
  t.mock.method(AbortSignal, 'timeout', (ms) => {
    limits.push(ms);
    return new AbortController().signal;
  });
  for (const budget of [600_000, 2500]) {
    const state = fixture(async () => response([entry()]), budget);
    await waitForCrates([requirement], state.options);
  }
  assert.deepEqual(limits, [60_000, 2500]);
});

test('an already available version returns immediately and duplicate requirements are queried once', async () => {
  let calls = 0;
  const state = fixture(async () => { calls += 1; return response([entry({v: 2})]); });
  await waitForCrates([requirement, requirement], state.options);
  assert.equal(calls, 1);
  assert.equal(state.elapsed(), 0);
});

test('missing exact versions time out instead of accepting a newer or similar version', async () => {
  const state = fixture(async () => response([entry({vers: '1.49.1'}), entry({vers: '1.49.0-beta.1'})]));
  await assert.rejects(waitForCrates([requirement], state.options), /timed out.*mhome-core-api@1.49.0/);
  assert.equal(state.elapsed(), 30);
});

test('missing index, throttling, server errors and network failures have a bounded retry', async () => {
  for (const status of [404, 408, 429, 503, 'network']) {
    let calls = 0;
    const state = fixture(async () => {
      calls += 1;
      if (calls > 1) return response([entry()]);
      if (status === 'network') throw new TypeError('network unavailable');
      return response([], status);
    });
    await waitForCrates([requirement], state.options);
    assert.equal(calls, 2);
    assert.equal(state.elapsed(), 10);
  }
  const state = fixture(async () => { throw new Error('offline'); });
  await assert.rejects(waitForCrates([requirement], state.options), /timed out.*offline/);
  assert.equal(state.elapsed(), 30);
});

test('yanked, malformed, unsupported and forbidden responses fail without retrying', async () => {
  for (const [makeResponse, message] of [
    [() => response([entry({yanked: true})]), /yanked/],
    [() => response([entry({yanked: undefined})]), /invalid or unsupported/],
    [() => response([entry({cksum: 'bad'})]), /invalid or unsupported/],
    [() => response([entry({v: 3})]), /invalid or unsupported/],
    [() => response([entry({name: 'other-crate'})]), /unexpected package/],
    [() => new Response('{broken'), /invalid Cargo index JSON/],
    [() => response([], 403), /HTTP 403/],
  ]) {
    let calls = 0;
    const state = fixture(async () => { calls += 1; return makeResponse(); });
    await assert.rejects(waitForCrates([requirement], state.options), message);
    assert.equal(calls, 1);
    assert.equal(state.elapsed(), 0);
  }
});

test('multiple dependencies share one deadline and ready dependencies are not polled again', async () => {
  const calls = [];
  const state = fixture(async (url) => {
    calls.push(url);
    return url === indexUrl(name) ? response([entry()]) : response([]);
  });
  await assert.rejects(waitForCrates([requirement, {name: 'other-crate', version: '2.0.0'}], state.options), /timed out.*other-crate@2.0.0/);
  assert.equal(calls.filter((url) => url === indexUrl(name)).length, 1);
  assert.equal(state.elapsed(), 30);
});

test('the deadline also bounds a server that sends headers but stalls the response body', async () => {
  const server = createServer((_req, res) => { res.writeHead(200); res.flushHeaders(); });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  try {
    const url = `http://127.0.0.1:${server.address().port}`;
    const start = performance.now();
    await assert.rejects(waitForCrates([requirement], {
      timeoutMs: 100, intervalMs: 10, log: () => {},
      fetchImpl: (_indexUrl, options) => fetch(url, options),
    }), /timed out/);
    assert.ok(performance.now() - start < 3000);
  } finally {
    server.closeAllConnections();
    await new Promise((done) => server.close(done));
  }
});

test('dependency selection uses Cargo package names and declared pins across dependency kinds', () => {
  const metadata = {
    workspace_members: ['consumer-id', 'core-id'],
    packages: [
      {id: 'consumer-id', name: 'consumer', dependencies: [
        {name, rename: 'core-api', req: '=1.49.0', path: '/core', registry: null},
        {name, req: '=1.48.0', path: '/core', registry: null, kind: 'build', target: 'cfg(windows)'},
        {name: 'serde', req: '^1', path: null},
      ]},
      {id: 'core-id', name, version: '1.50.0', dependencies: []},
    ],
  };
  assert.deepEqual(dependencyRequirements(metadata, 'consumer'), [requirement, {name, version: '1.48.0'}]);
  assert.deepEqual(dependencyRequirements(metadata, name), []);
  assert.throws(() => dependencyRequirements(metadata, 'missing'), /not found/);
  metadata.packages[0].dependencies[0].req = '^1.49';
  assert.throws(() => dependencyRequirements(metadata, 'consumer'), /unsupported release dependency/);
});

function publishFixture({packageName = 'mhome-os-permissions', packageVersion = '1.4.30', directory = 'os-permissions', dependencyFailure = false, readinessFailure = false, cargoFailure = '', published = false, dryRun = false, metadataJson, targetDirectory = 'target', largeMetadata = false, metadataStatus = 0} = {}) {
  const root = mkdtempSync(join(tmpdir(), 'foundation-publish-index-'));
  try {
    const bin = join(root, 'bin');
    mkdirSync(bin);
    mkdirSync(join(root, 'crates', directory), {recursive: true});
    writeFileSync(join(root, 'crates', directory, 'Cargo.toml'), `version = "${packageVersion}"\n`);
    const audit = join(root, 'commands');
    const target = join(root, targetDirectory);
    const metadata = join(root, 'metadata.json');
    writeFileSync(metadata, metadataJson ?? JSON.stringify({target_directory: target, padding: largeMetadata ? 'x'.repeat(256 * 1024) : ''}));
    const executable = (name, body) => writeFileSync(join(bin, name), `#!/usr/bin/env bash\nset -eu\n${body}\n`, {mode: 0o755});
    executable('node', `
printf 'node %s\\n' "$*" >> "$AUDIT"
if [[ "$2" == --dependencies-of ]]; then exit "$DEPENDENCY_STATUS"; fi
exit "$READINESS_STATUS"`);
    executable('cargo', `
printf 'cargo %s\\n' "$*" >> "$AUDIT"
if [[ "$1" == "$CARGO_FAILURE" ]]; then exit 101; fi
if [[ "$1" == metadata ]]; then
  cat "$METADATA_FILE"
  exit "$METADATA_STATUS"
fi
if [[ "$1" == publish && "$*" == *--dry-run* ]]; then
  mkdir -p "$FAKE_TARGET/package/tmp-crate"
  printf temporary > "$FAKE_TARGET/package/tmp-crate/$PACKAGE_NAME-$PACKAGE_VERSION.crate"
fi
if [[ "$1" == package ]]; then
  mkdir -p "$FAKE_TARGET/package"
  printf prepared > "$FAKE_TARGET/package/$PACKAGE_NAME-$PACKAGE_VERSION.crate"
fi
if [[ "$1" == publish && "$*" != *--dry-run* ]]; then
  echo 'warning: timed out waiting for registry index' >&2
fi`);
    executable('curl', 'exit "$UPLOAD_API_STATUS"');
    executable('npm', 'printf \'npm %s\\n\' "$*" >> "$AUDIT"; exit 99');
    writeFileSync(join(bin, 'python3'), registryPythonFixture(`
require('node:fs').appendFileSync(process.env.AUDIT, 'registry ' + args.join(' ') + '\\n');
if (operation === 'exists') process.exit(process.env.UPLOAD_API_STATUS === '0' ? 0 : 3);
`), {mode: 0o755});
    const args = [fileURLToPath(new URL('../publish-tag.sh', import.meta.url)), `${packageName}-v${packageVersion}`];
    if (!dryRun) args.push('--publish');
    const result = spawnSync('bash', args, {
      cwd: root, encoding: 'utf8', timeout: 15000, env: {
        ...process.env, PATH: `${bin}:${process.env.PATH}`, AUDIT: audit,
        DEPENDENCY_STATUS: dependencyFailure ? '1' : '0', READINESS_STATUS: readinessFailure ? '1' : '0',
        CARGO_FAILURE: cargoFailure, UPLOAD_API_STATUS: published ? '0' : '22',
        PACKAGE_NAME: packageName, PACKAGE_VERSION: packageVersion,
        FAKE_TARGET: target, METADATA_FILE: metadata, METADATA_STATUS: String(metadataStatus),
      },
    });
    return {...result, target, commands: readFileSync(audit, 'utf8').trim().split('\n')};
  } finally {
    rmSync(root, {recursive: true, force: true});
  }
}

for (const directory of ['person-api', 'llm-api']) {
  const packageName = `mhome-${directory}`;
  test(`${packageName} tags run the crate release gates without npm publication`, () => {
    const options = {packageName, packageVersion: '0.1.0', directory};
    const result = publishFixture(options);
    assert.equal(result.status, 0, result.stderr);
    assert.ok(result.commands[0].endsWith(`--dependencies-of ${packageName}`));
    for (const command of ['clippy', 'test', 'publish', 'package']) {
      assert.ok(result.commands.some((line) => line.startsWith(`cargo ${command} -p ${packageName} `)));
    }
    assert.ok(result.commands.some((line) => line.endsWith(`${packageName} 0.1.0`)));
    assert.ok(result.commands.some((line) => line.includes(`verify crate ${packageName} 0.1.0 `)));
    assert.equal(result.commands.some((line) => line.includes('stage-protocol-package')), false);
    assert.equal(result.commands.some((line) => line.startsWith('npm ')), false);
    const blocked = publishFixture({...options, dependencyFailure: true});
    assert.equal(blocked.status, 1);
    assert.equal(blocked.commands.length, 1);
  });
}

test('publishing waits for dependencies before Cargo and checks its own index after upload', () => {
  const result = publishFixture();
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.commands[0], /wait-for-crates.mjs --dependencies-of mhome-os-permissions$/);
  const index = result.commands.findIndex((line) => /wait-for-crates.mjs mhome-os-permissions 1.4.30$/.test(line));
  const verified = result.commands.findIndex((line) => /registry .* verify crate mhome-os-permissions 1.4.30 /.test(line));
  assert.ok(index >= 0 && verified > index);
  assert.equal(result.commands.filter((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')).length, 1);
});

test('real Python consumes large metadata and preserves a nondefault target containing spaces', () => {
  const result = publishFixture({largeMetadata: true, targetDirectory: 'build cache/custom target'});
  assert.equal(result.status, 0, result.stderr);
  assert.ok(result.commands.some((line) => line.includes(`verify crate mhome-os-permissions 1.4.30 ${result.target}/package/`)));
});

for (const [metadataJson, error] of [['not-json', /JSONDecodeError/], ['{}', /KeyError.*target_directory/]]) {
  test(`invalid Cargo metadata blocks upload: ${metadataJson}`, () => {
    const result = publishFixture({metadataJson});
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, error);
    assert.equal(result.commands.some((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')), false);
    assert.equal(result.commands.some((line) => line.startsWith('registry ')), false);
  });
}

test('Cargo metadata failure is preserved even when it writes valid JSON', () => {
  const result = publishFixture({metadataStatus: 101});
  assert.equal(result.status, 101, result.stderr);
  assert.equal(result.commands.some((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')), false);
  assert.equal(result.commands.some((line) => line.startsWith('registry ')), false);
});

test('unrecognized Python calls cannot silently succeed in publication fixtures', () => {
  const root = mkdtempSync(join(tmpdir(), 'foundation-python-boundary-'));
  try {
    const script = join(root, 'python3');
    writeFileSync(script, registryPythonFixture("throw new Error('Unexpected registry handler call');"), {mode: 0o755});
    const result = spawnSync(script, ['-B', '/unexpected-script.py', 'exists', 'crate', name, version], {encoding: 'utf8', timeout: 5000});
    assert.equal(result.status, 2, result.stderr);
    assert.match(result.stderr, /Unexpected Python invocation/);
  } finally {
    rmSync(root, {recursive: true, force: true});
  }
});

test('unavailable dependency blocks packaging and upload', () => {
  const result = publishFixture({dependencyFailure: true});
  assert.equal(result.status, 1);
  assert.equal(result.commands.length, 1);
});

test('Cargo success with an index timeout cannot produce a green release job', () => {
  const result = publishFixture({readinessFailure: true});
  assert.equal(result.status, 1);
  assert.match(result.stderr, /timed out waiting/);
  assert.equal(result.commands.filter((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')).length, 1);
});

test('an already uploaded package skips uploading but must still pass index readiness', () => {
  const result = publishFixture({published: true, readinessFailure: true});
  assert.equal(result.status, 1);
  assert.equal(result.commands.some((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')), false);
  assert.match(result.commands.at(-1), /mhome-os-permissions 1.4.30$/);
});

test('deterministic Cargo failures are not retried or treated as propagation delays', () => {
  const result = publishFixture({cargoFailure: 'clippy'});
  assert.equal(result.status, 101);
  assert.equal(result.commands.filter((line) => line.startsWith('cargo clippy')).length, 1);
  assert.equal(result.commands.some((line) => line.startsWith('cargo publish')), false);
});

test('reference archive packaging failure blocks both uploads without retrying', () => {
  const result = publishFixture({cargoFailure: 'package'});
  assert.equal(result.status, 101);
  assert.equal(result.commands.filter((line) => line.startsWith('cargo package')).length, 1);
  assert.equal(result.commands.some((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')), false);
  assert.equal(result.commands.some((line) => /registry .* (exists|verify) /.test(line)), false);
});

test('verification-only publication checks dependencies without uploading or waiting for its own unpublished version', () => {
  const result = publishFixture({dryRun: true, readinessFailure: true});
  assert.equal(result.status, 0, result.stderr);
  assert.equal(result.commands.filter((line) => line.startsWith('node ')).length, 1);
  assert.equal(result.commands.some((line) => line.startsWith('cargo publish') && !line.includes('--dry-run')), false);
});

test('Host Auth publication verifies optional custody and signing features before upload', () => {
  const result = publishFixture({packageName: 'mhome-host-auth', packageVersion: '2.1.0', directory: 'host-auth'});
  assert.equal(result.status, 0, result.stderr);
  const full = result.commands.findIndex(line => line.startsWith('cargo test ') && line.includes('--all-features'));
  const upload = result.commands.findIndex(line => line.startsWith('cargo publish ') && !line.includes('--dry-run'));
  assert.ok(full >= 0 && upload > full, result.commands.join('\n'));
  assert.ok(result.commands.some(line => line.startsWith('cargo clippy ') && line.includes('--all-features')));
});
