# Closed object references v1

This contract defines the shared transport value for Entity/Twin references. It
adds no Facade endpoint or authorization grant. The Integration object-model
contract owns authoring and lifecycle semantics.

Entity: `{"_type":"EntityRef","type":"package.Type","id":"provider-id","source":{"integrationId":"provider.integration"},"context":{}}`.
Twin: `{"_type":"TwinRef","type":"package.Type","uid":"core-uid"}`.

The marker is explicit. Ordinary objects containing id, uid or name remain Values.
Source has exactly one owner: `integrationId` for a concrete Provider Integration,
or `packageId` for a rootless Composite's own Entity operation. Only Integration
sources may carry `connectionId`; either source can carry an authorized
`associationId` when required. A package source does not create a fake Provider
root. Source never records a version, snapshot, endpoint, executable Plan or credentials. The
authenticated Space is supplied by the invocation, never granted by a reference.
Twin Provider ID is read from Core; it is not duplicated in a UID-only reference.

Context is a flat map of required locator fields. An empty map is valid.
Each field is a String, Bool or Integer in the inclusive range
`-9007199254740991..9007199254740991`. Names must be nonblank and cannot
be `_type`. No coercions, nulls, typed wrappers, arrays or nested objects are
allowed. Binding code evaluates declared locator projections before constructing
the reference. The runtime never interprets strings as expressions or
replays Discovery. Providers must not declare credentials, mutable parent data,
or captured environments as locator parameters. Wire validation checks this
small reference envelope, not the complete business result object.

For reference resolution, check numeric context fields at the first JSON boundary
that has the original token, before constructing an ordinary Number. Decimal
fractions and exponent notation are valid only if the exact result is an
in-range mathematical integer. Accept at most 1000 characters per numeric token.
Reject duplicate locator keys, including equivalent JSON escapes.
Forward an integer token, except that negative zero is written as `-0.0`.
For example, `1.2e1` is 12, while `1.00000000000000001` and `1e-400` are errors.
A single invalid locator fails the batch before any Provider call. Do not apply
these rules to ordinary business Numbers or convert text IDs to numbers.
Typed callers can only validate the value they received. Callers reading raw
JSON must preserve these tokens until validation. See the shared test vectors
in `fixtures/reference-integers.v1.json`. Both columns are text to avoid rounding
in the test loader. A null canonical value denotes rejection.

Entity equality uses type, id and full logical source. Context is not identity:
a provider must make IDs unique within the declared type/source namespace.
Binding comparison and read reuse additionally compare context using the existing
binary64 Number encoding: integer/floating spelling does not split a binding;
signed zero retains its wire representation. Use `same_binding`, not DTO structural
equality, for this comparison. A retained child
selection cannot silently adopt a different binding when its parent changes.
Twin equality uses type and uid. Neither operation loads object data or names.

References use the existing object constant wire encoding, with lexicographically
ordered keys and the explicit marker. JSON and binary round trips preserve the
whole binding. Entity.id and Twin.uid are available without hydration. Other
business fields require the subsequent demand-loading implementation.

The JSON schema and fixtures in this crate are canonical. Java and Rust consume
the same conformance cases. This step establishes the value/binding primitives;
compiler demand emission, operation dispatch and full runtime cutover have their
own later acceptance gates.
