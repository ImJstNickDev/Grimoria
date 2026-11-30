import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { parseStatusResponse } from "../src/index.ts";

const fixture = JSON.parse(
  readFileSync(new URL("../../../contracts/status-v1.json", import.meta.url), "utf8"),
);

test("parses the shared status fixture", () => {
  assert.deepEqual(parseStatusResponse(fixture.status), {
    kind: "ok",
    value: fixture.status,
  });
});

test("parses the shared error fixture", () => {
  assert.deepEqual(parseStatusResponse(fixture.error), {
    kind: "api-error",
    value: fixture.error,
  });
});

test("identifies an unknown protocol version before validating its payload", () => {
  assert.deepEqual(parseStatusResponse({ protocolVersion: 2, data: {} }), {
    kind: "unsupported-version",
    version: 2,
  });
});

test("rejects missing or non-object envelopes", () => {
  for (const payload of [null, [], {}]) {
    assert.deepEqual(parseStatusResponse(payload), { kind: "malformed" });
  }
});

test("rejects invalid version values", () => {
  for (const protocolVersion of [null, "1", 0, -1, 1.5, 0x1_0000_0000]) {
    assert.deepEqual(parseStatusResponse({ ...fixture.status, protocolVersion }), {
      kind: "malformed",
    });
  }
});

test("rejects incomplete or ambiguous payloads for the supported version", () => {
  for (const payload of [
    { ...fixture.status, correlationId: "" },
    { ...fixture.status, correlationId: " " },
    { ...fixture.status, release: { version: "0.1.0" } },
    { ...fixture.status, release: { version: null, revision: "local" } },
    { ...fixture.error, error: { code: "method_not_allowed" } },
    { ...fixture.error, error: { code: "", message: "Method not allowed" } },
    { ...fixture.status, error: fixture.error.error },
    { ...fixture.status, error: null },
  ]) {
    assert.deepEqual(parseStatusResponse(payload), { kind: "malformed" });
  }
});

test("allows additional fields on a supported response", () => {
  assert.deepEqual(
    parseStatusResponse({
      ...fixture.status,
      release: { ...fixture.status.release, buildDate: "2026-11-30" },
      extra: true,
    }),
    { kind: "ok", value: fixture.status },
  );
});
