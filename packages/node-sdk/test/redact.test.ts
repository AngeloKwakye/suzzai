import { expect, it } from "vitest";
import cases from "../../contracts/redaction-cases.json" with { type: "json" };
import { isSecretName, redactText } from "../src/redact.js";

it.each(cases.text)("redaction: $name", ({ input, expected }) => {
  expect(redactText(input)).toBe(expected);
  expect(redactText(expected)).toBe(expected);
});

it("recognizes secret names", () => {
  expect(cases.names.secret.filter((name) => !isSecretName(name))).toEqual([]);
  expect(cases.names.safe.filter(isSecretName)).toEqual([]);
});

it.each([
  "a",
  " ",
  "1",
  "a-",
  "eyJ",
  "password",
  'password="',
  "a://",
  "bearer ",
  "-----BEGIN PRIVATE KEY-----",
])("stays fast on hostile input: %j", (piece) => {
  const text = piece.repeat(65536 / piece.length);
  const start = performance.now();
  redactText(text);
  expect(performance.now() - start).toBeLessThan(500);
});
