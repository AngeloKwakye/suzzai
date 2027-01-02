<?php

namespace Suzzai\Laravel;

/**
 * Removes secrets from text before it leaves the application.
 *
 * The rules match the server's, and `packages/contracts/redaction-cases.json`
 * tests both.
 */
final class Redactor
{
    private const REDACTED = '[redacted]';

    /** Applied in this order. */
    private const PATTERNS = [
        '/-----BEGIN [A-Z ]{0,30}PRIVATE KEY-----[^-]*(?:-(?!----BEGIN)[^-]*)*?-----END [A-Z ]{0,30}PRIVATE KEY-----/u' => self::REDACTED,
        // Headers that are secret up to the end of the line.
        '/((?:set-)?cookie["\']?\s*[:=]\s*|authorization["\']?\s*[:=]\s*)[^\r\n]+/iu' => '$1[redacted]',
        // Passwords in URLs.
        '~([A-Za-z][A-Za-z0-9+.-]{0,20}://[^\s:/@]{0,256}):[^\s/]{1,1024}@~u' => '$1:[redacted]@',
        '~(bearer\s+)[A-Za-z0-9._\~+/=-]{8,}~iu' => '$1[redacted]',
        // JSON web tokens.
        '/(?<![A-Za-z0-9_-])(?=([A-Za-z0-9_-]*?)eyJ)\1eyJ(?=([A-Za-z0-9_-]{5,}))\2\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*/u' => '$1'.self::REDACTED,
        // Keys with a well-known prefix.
        '/szi_[0-9a-f]{20,}|sk-[A-Za-z0-9_-]{16,}|gh[pousr]_[A-Za-z0-9]{20,}|xox[abprs]-[A-Za-z0-9-]{10,}|AKIA[0-9A-Z]{16}|[srp]k_(?:live|test)_[A-Za-z0-9]{10,}/u' => self::REDACTED,
        // Values assigned to a name that sounds secret. The value can't start
        // with a colon, so `PasswordController::store` is left alone.
        '/((?:password|passwd|pwd|secret|token|api[_-]?key|access[_-]?key|private[_-]?key|session[_-]?id|credential|cvv|cvc)[A-Za-z0-9_-]{0,64}["\']?\s{0,20}(?:=>|=|:)\s{0,20})("[^"]{0,4096}"|\'[^\']{0,4096}\'|[^\s,;&"\'}\]):=>\[][^\s,;&"\'}\])]*)/iu' => '$1[redacted]',
    ];

    private const CARD_NUMBER = '/[0-9](?:[ -]?[0-9]){12,18}/u';

    private const SECRET_NAME = '/password|passwd|pwd|secret|token|apikey|accesskey|privatekey|authorization|cookie|sessionid|credential|cvv|cvc/';

    /** @param list<string> $custom More patterns to remove */
    public function __construct(private readonly array $custom = []) {}

    public function text(string $text): string
    {
        $text = mb_scrub($text, 'UTF-8');
        $text = preg_replace(array_keys(self::PATTERNS), array_values(self::PATTERNS), $text);
        $text = $text === null ? null : preg_replace_callback(
            self::CARD_NUMBER,
            fn (array $match) => self::passesLuhn($match[0]) ? self::REDACTED : $match[0],
            $text,
        );
        foreach ($this->custom as $pattern) {
            // An invalid pattern raises a warning and returns null.
            $text = $text === null ? null : @preg_replace($pattern, self::REDACTED, $text);
        }

        // Text that could not be checked must not be sent.
        return $text ?? '[removed because it could not be checked for secrets]';
    }

    /** Redacts a value whose name may already give it away. */
    public function named(string $name, string $value): string
    {
        return self::isSecretName($name) ? self::REDACTED : $this->text($value);
    }

    public static function isSecretName(string $name): bool
    {
        return preg_match(self::SECRET_NAME, str_replace(['_', '-'], '', strtolower($name))) === 1;
    }

    /** The checksum that every payment card number satisfies. */
    private static function passesLuhn(string $number): bool
    {
        $sum = 0;
        foreach (str_split(strrev((string) preg_replace('/\D/', '', $number))) as $i => $digit) {
            $value = (int) $digit * ($i % 2 + 1);
            $sum += $value > 9 ? $value - 9 : $value;
        }

        return $sum % 10 === 0;
    }
}
