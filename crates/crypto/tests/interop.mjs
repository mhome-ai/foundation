// Independent OpenSSL-backed consumer of Rust and checked-in Node vectors.
import assert from 'node:assert/strict';
import { createHash, createPublicKey, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';
const rust = JSON.parse(readFileSync(process.argv[2], 'utf8'));
const node = JSON.parse(readFileSync(new URL('../fixtures/es256.json', import.meta.url), 'utf8'));
for (const vector of [rust, node]) {
  const { crv, kty, x, y } = vector.jwk;
  assert.equal(createHash('sha256').update(JSON.stringify({crv,kty,x,y})).digest('base64url'),vector.kid);
  const [header, payload, signature] = vector.jws.split('.');
  assert.deepEqual(JSON.parse(Buffer.from(header,'base64url')), {alg:'ES256',typ:'meow-crypto-conformance+jwt',kid:vector.kid});
  assert.equal(verify('sha256',Buffer.from(`${header}.${payload}`),{key:createPublicKey({key:vector.jwk,format:'jwk'}),dsaEncoding:'ieee-p1363'},Buffer.from(signature,'base64url')),true);
  assert.deepEqual(JSON.parse(Buffer.from(payload,'base64url')), {nonce:'fictional',nested:{spaceId:'test-space'},sequence:9007199254740991});
}
assert.equal(rust.kid,node.kid);
console.log('Rust ↔ Node/OpenSSL ES256 conformance passed');
