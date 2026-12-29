<?php

namespace Suzzai\Laravel\Tests;

use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\TestCase;
use Suzzai\Laravel\Redactor;

final class RedactorTest extends TestCase
{
    /** @return array<string, mixed> */
    private static function cases(): array
    {
        return json_decode((string) file_get_contents(__DIR__.'/../../contracts/redaction-cases.json'), true);
    }

    /** @return iterable<string, array{string, string}> */
    public static function texts(): iterable
    {
        foreach (self::cases()['text'] as $case) {
            yield $case['name'] => [$case['input'], $case['expected']];
        }
    }

    #[DataProvider('texts')]
    public function test_matches_the_shared_cases(string $input, string $expected): void
    {
        $redactor = new Redactor;
        $this->assertSame($expected, $redactor->text($input));
        $this->assertSame($expected, $redactor->text($expected));
    }

    public function test_recognizes_secret_names(): void
    {
        ['secret' => $secret, 'safe' => $safe] = self::cases()['names'];
        $this->assertSame($secret, array_values(array_filter($secret, Redactor::isSecretName(...))));
        $this->assertSame([], array_filter($safe, Redactor::isSecretName(...)));
    }

    public function test_removes_text_that_matches_custom_patterns(): void
    {
        $this->assertSame('[redacted] failed', (new Redactor(['/customer-\d+/']))->text('customer-42 failed'));
    }

    public function test_never_returns_text_it_could_not_check(): void
    {
        $this->assertStringNotContainsString('hello', (new Redactor(['/(broken']))->text('hello'));
        $this->assertSame('? password=[redacted]', (new Redactor)->text("\xff password=x"));
    }

    #[DataProvider('hostilePieces')]
    public function test_stays_fast_on_hostile_input(string $piece): void
    {
        $start = microtime(true);
        (new Redactor)->text(str_repeat($piece, intdiv(65536, strlen($piece))));
        $this->assertLessThan(0.5, microtime(true) - $start);
    }

    /** @return iterable<array{string}> */
    public static function hostilePieces(): iterable
    {
        foreach (['a', ' ', '1', 'a-', 'eyJ', 'password', 'password="', 'a://', 'bearer ', '-----BEGIN PRIVATE KEY-----'] as $piece) {
            yield $piece => [$piece];
        }
    }
}
