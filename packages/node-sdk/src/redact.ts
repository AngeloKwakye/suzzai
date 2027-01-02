/**
 * Removes secrets from text before it leaves the application.
 *
 * The rules match the server's, and `packages/contracts/redaction-cases.json`
 * tests both. The length limits keep hostile input from blocking the
 * application, because these run on its main thread.
 */

const REDACTED = "[redacted]";

const PATTERNS: [pattern: RegExp, replacement: string][] = [
  [
    /-----BEGIN [A-Z ]{0,30}PRIVATE KEY-----[^-]*(?:-(?!----BEGIN)[^-]*)*?-----END [A-Z ]{0,30}PRIVATE KEY-----/g,
    REDACTED,
  ],
  // Headers that are secret up to the end of the line.
  [
    /((?:set-)?cookie["']?\s*[:=]\s*|authorization["']?\s*[:=]\s*)[^\r\n]+/gi,
    `$1${REDACTED}`,
  ],
  // Passwords in URLs.
  [
    /([A-Za-z][A-Za-z0-9+.-]{0,20}:\/\/[^\s:/@]{0,256}):[^\s/]{1,1024}@/g,
    `$1:${REDACTED}@`,
  ],
  [/(bearer\s+)[A-Za-z0-9._~+/=-]{8,}/gi, `$1${REDACTED}`],
  // JSON web tokens. Each run of characters is read once: a lookahead with a
  // backreference never tries a shorter match.
  [
    /(?<![A-Za-z0-9_-])(?=([A-Za-z0-9_-]*?)eyJ)\1eyJ(?=([A-Za-z0-9_-]{5,}))\2\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*/g,
    `$1${REDACTED}`,
  ],
  // Keys with a well-known prefix.
  [
    /szi_[0-9a-f]{20,}|sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|xox[abprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|[srp]k_(?:live|test)_[A-Za-z0-9]{10,}/g,
    REDACTED,
  ],
  // Values assigned to a name that sounds secret. The value can't start with a
  // colon, so `PasswordController::store` is left alone.
  [
    /((?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|session[_-]?id|credential|cvv|cvc)[A-Za-z0-9_-]{0,64}["']?\s{0,20}(?:=>|=|:)\s{0,20})("[^"]{0,4096}"|'[^']{0,4096}'|[^\s,;&"'}\]):=>[][^\s,;&"'}\])]*)/gi,
    `$1${REDACTED}`,
  ],
];

const CARD_NUMBER = /[0-9](?:[ -]?[0-9]){12,18}/g;

const SECRET_NAME =
  /password|passwd|pwd|secret|token|apikey|accesskey|privatekey|authorization|cookie|sessionid|credential|cvv|cvc/;

export function redactText(text: string): string {
  let result = text;
  for (const [pattern, replacement] of PATTERNS) {
    result = result.replace(pattern, replacement);
  }
  return result.replace(CARD_NUMBER, (number) =>
    passesLuhn(number) ? REDACTED : number,
  );
}

/** Redacts a value whose name may already give it away. */
export function redactNamed(name: string, value: string): string {
  return isSecretName(name) ? REDACTED : redactText(value);
}

export function isSecretName(name: string): boolean {
  return SECRET_NAME.test(name.toLowerCase().replace(/[_-]/g, ""));
}

/** The checksum that every payment card number satisfies. */
function passesLuhn(number: string): boolean {
  let sum = 0;
  let double = false;
  for (const character of number.replace(/\D/g, "").split("").reverse()) {
    const digit = Number(character) * (double ? 2 : 1);
    sum += digit > 9 ? digit - 9 : digit;
    double = !double;
  }
  return sum % 10 === 0;
}
