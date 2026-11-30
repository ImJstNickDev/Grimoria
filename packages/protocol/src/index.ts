export const PROTOCOL_VERSION = 1;
export const STATUS_PATH = "/api/v1/status";

interface ResponseEnvelope {
  protocolVersion: typeof PROTOCOL_VERSION;
  correlationId: string;
}

export interface StatusResponse extends ResponseEnvelope {
  release: {
    version: string;
    revision: string;
  };
}

export interface ErrorResponse extends ResponseEnvelope {
  error: {
    code: string;
    message: string;
  };
}

export type StatusParseResult =
  | { kind: "ok"; value: StatusResponse }
  | { kind: "api-error"; value: ErrorResponse }
  | { kind: "unsupported-version"; version: number }
  | { kind: "malformed" };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

export function parseStatusResponse(input: unknown): StatusParseResult {
  if (!isRecord(input)) {
    return { kind: "malformed" };
  }

  const { protocolVersion } = input;
  if (
    typeof protocolVersion !== "number" ||
    !Number.isInteger(protocolVersion) ||
    protocolVersion < 1 ||
    protocolVersion > 0xffff_ffff
  ) {
    return { kind: "malformed" };
  }

  if (protocolVersion !== PROTOCOL_VERSION) {
    return { kind: "unsupported-version", version: protocolVersion };
  }

  const { correlationId, release, error } = input;
  if (!isNonBlankString(correlationId)) {
    return { kind: "malformed" };
  }

  if (!("error" in input) && isRecord(release)) {
    const { version, revision } = release;
    if (isNonBlankString(version) && isNonBlankString(revision)) {
      return {
        kind: "ok",
        value: { protocolVersion, correlationId, release: { version, revision } },
      };
    }
  }

  if (!("release" in input) && isRecord(error)) {
    const { code, message } = error;
    if (isNonBlankString(code) && isNonBlankString(message)) {
      return {
        kind: "api-error",
        value: { protocolVersion, correlationId, error: { code, message } },
      };
    }
  }

  return { kind: "malformed" };
}
