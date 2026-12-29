<?php

namespace Suzzai\Laravel\Facades;

use Illuminate\Support\Facades\Facade;

/**
 * @method static void captureException(\Throwable $exception, array<array-key, scalar|null> $tags = [])
 * @method static void captureMessage(string $message, string $severity = 'info', array<array-key, scalar|null> $tags = [])
 * @method static void setTag(string $name, string|int|float|bool|null $value)
 * @method static void setUserContext(string|int|null $id)
 * @method static bool flush()
 * @method static bool isEnabled()
 * @method static string|null problem()
 *
 * @see \Suzzai\Laravel\Suzzai
 */
final class Suzzai extends Facade
{
    // Laravel replaces the instance for every request and job.
    protected static $cached = false;

    protected static function getFacadeAccessor(): string
    {
        return \Suzzai\Laravel\Suzzai::class;
    }
}
