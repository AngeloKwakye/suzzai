<?php

namespace Suzzai\Laravel;

use Closure;
use Illuminate\Contracts\Queue\Job;
use Illuminate\Database\QueryException;
use Illuminate\Foundation\Application;
use Illuminate\Support\Str;
use Throwable;
use WeakMap;

/**
 * Captures events. Laravel makes a new one for every request and job, so tags
 * and the user never carry over to the next.
 */
final class Suzzai
{
    public const VERSION = '0.1.0';

    private const SEVERITIES = ['debug', 'info', 'warning', 'error', 'critical'];

    private const LABEL_MAX = 200;

    private const MESSAGE_MAX = 8192;

    private const STACK_TRACE_MAX = 32768;

    private const TAGS_MAX = 32;

    private const TAG_NAME_MAX = 64;

    private const TAG_VALUE_MAX = 256;

    private const CAUSES_MAX = 5;

    /** @var array<array-key, scalar|null> */
    private array $tags = [];

    private ?string $userId = null;

    /** @var WeakMap<Throwable, true> Exceptions that were already captured */
    private WeakMap $seen;

    /** @param array<string, mixed> $config */
    public function __construct(
        private readonly Application $app,
        private readonly ?Transport $transport,
        private readonly Redactor $redactor,
        private readonly array $config,
    ) {
        $this->seen = new WeakMap;
    }

    /** @param array<array-key, scalar|null> $tags */
    public function captureException(Throwable $exception, array $tags = []): void
    {
        $this->capture('exception', 'error', $tags, function () use ($exception) {
            return $this->isNew($exception) ? ['exception' => $this->describe($exception)] : null;
        });
    }

    /** @param array<array-key, scalar|null> $tags */
    public function captureMessage(string $message, string $severity = 'info', array $tags = []): void
    {
        $severity = in_array($severity, self::SEVERITIES, true) ? $severity : 'info';
        $this->capture('log', $severity, $tags, function () use ($message) {
            $message = $this->clean($message, self::MESSAGE_MAX);

            return $message === '' ? null : ['message' => $message];
        });
    }

    /** Laravel calls this through the service provider. */
    public function captureFailedJob(Job $job, Throwable $exception): void
    {
        $this->capture('job_failure', 'error', [], function () use ($job, $exception) {
            return $this->isNew($exception) ? [
                'exception' => $this->describe($exception),
                'job' => array_filter([
                    'name' => $this->label($job->resolveName()) ?: 'unknown',
                    'queue' => $this->label((string) $job->getQueue()),
                    'attempts' => $job->attempts(),
                ], fn ($value) => $value !== ''),
            ] : null;
        });
    }

    /** Applies to the current request or job. */
    public function setTag(string $name, string|int|float|bool|null $value): void
    {
        $this->tags[$name] = $value;
    }

    /** Applies to the current request or job. */
    public function setUserContext(string|int|null $id): void
    {
        $this->userId = $id === null ? null : (string) $id;
    }

    /**
     * Sends waiting events now, instead of after the response or job. Returns
     * whether none are left.
     */
    public function flush(): bool
    {
        return $this->transport?->flush() ?? true;
    }

    /** The last problem with sending, if any. */
    public function problem(): ?string
    {
        return $this->transport?->problem();
    }

    public function isEnabled(): bool
    {
        return $this->transport !== null;
    }

    /**
     * Nothing in here may throw, because it runs inside someone's error path.
     *
     * @param  array<array-key, scalar|null>  $tags
     * @param  Closure(): (array<string, mixed>|null)  $describe
     */
    private function capture(string $type, string $severity, array $tags, Closure $describe): void
    {
        if ($this->transport === null) {
            return;
        }
        try {
            $sampleRate = (float) ($this->config['sample_rate'] ?? 1);
            if ($sampleRate < 1 && mt_rand() / mt_getrandmax() >= $sampleRate) {
                return;
            }
            $details = $describe();
            if ($details === null) {
                return;
            }
            $this->transport->add(array_filter([
                'schema_version' => '1.0',
                'event_id' => (string) Str::uuid(),
                'type' => $type,
                'severity' => $severity,
                'occurred_at' => now('UTC')->format('Y-m-d\TH:i:s.v\Z'),
                'sdk' => ['name' => 'suzzai/laravel', 'version' => self::VERSION],
                'service' => $this->service(),
                ...$details,
                'request' => $this->request(),
                'user' => $this->user(),
                'tags' => $this->cleanTags(array_replace($this->tags, $tags)),
            ], fn ($value) => $value !== null));
        } catch (Throwable $error) {
            $this->transport->report('Could not capture an event: '.$error::class);
        }
    }

    private function isNew(Throwable $exception): bool
    {
        if (isset($this->seen[$exception])) {
            return false;
        }
        $this->seen[$exception] = true;
        foreach ((array) ($this->config['ignore'] ?? []) as $class) {
            if ($exception instanceof $class) {
                return false;
            }
        }

        return true;
    }

    /** @return array<string, string> */
    private function describe(Throwable $exception): array
    {
        $trace = [];
        $current = $exception;
        while ($current !== null && count($trace) < self::CAUSES_MAX) {
            $trace[] = $this->trace($current);
            $current = $current->getPrevious();
        }

        return [
            'type' => $this->label($this->typeOf($exception)),
            'message' => $this->clean($this->messageOf($exception), self::MESSAGE_MAX),
            'stack_trace' => $this->clean(implode("\nCaused by: ", $trace), self::STACK_TRACE_MAX),
        ];
    }

    /** PHP's own trace can include arguments, which may be secret. */
    private function trace(Throwable $exception): string
    {
        $lines = ["{$this->typeOf($exception)}: {$this->messageOf($exception)}"];
        $lines[] = "    at {$this->file($exception->getFile())}:{$exception->getLine()}";
        foreach ($exception->getTrace() as $frame) {
            $function = Str::before($frame['class'] ?? '', "\0").($frame['type'] ?? '').$frame['function'];
            $place = isset($frame['file']) ? $this->file($frame['file']).':'.($frame['line'] ?? 0) : 'internal';
            $lines[] = "    at {$function} ({$place})";
        }

        return implode("\n", $lines);
    }

    private function file(string $path): string
    {
        return Str::after($path, $this->app->basePath().DIRECTORY_SEPARATOR);
    }

    private function typeOf(Throwable $exception): string
    {
        // The name of an anonymous class ends with a null byte and its file.
        return Str::before($exception::class, "\0");
    }

    private function messageOf(Throwable $exception): string
    {
        // Laravel puts the values of a query in the message.
        if ($exception instanceof QueryException) {
            $cause = $exception->getPrevious()?->getMessage() ?? 'Query failed';

            return "{$cause} (SQL: {$exception->getSql()})";
        }

        return $exception->getMessage();
    }

    /** @return array<string, string> */
    private function service(): array
    {
        $name = $this->config['service'] ?? $this->app->make('config')->get('app.name');

        return array_filter([
            'name' => $this->label((string) $name) ?: 'laravel',
            'version' => $this->label((string) ($this->config['release'] ?? '')),
            'runtime' => 'php-'.PHP_VERSION,
            'framework' => 'laravel-'.$this->app->version(),
        ], fn ($value) => $value !== '');
    }

    /** @return array<string, string>|null */
    private function request(): ?array
    {
        if (! $this->app->bound('request')) {
            return null;
        }
        $request = $this->app->make('request');
        // The pattern, such as users/{user}, groups better and holds no
        // personal data.
        $route = $request->route();
        $path = is_object($route) ? $route->uri() : null;
        // Laravel makes up a request for commands and jobs.
        if ($path === null && $this->app->runningInConsole()) {
            return null;
        }
        $id = $request->headers->get('X-Request-Id');

        return array_filter([
            'method' => mb_substr($this->label($request->getMethod()), 0, 20),
            'path' => $this->clean('/'.ltrim($path ?? $request->path(), '/'), 2048),
            'request_id' => $this->label((string) $id),
        ], fn ($value) => $value !== '');
    }

    /** @return array{id: string}|null */
    private function user(): ?array
    {
        $id = $this->label((string) $this->userId);

        return $id === '' ? null : ['id' => $id];
    }

    /** @param array<array-key, scalar|null> $tags */
    private function cleanTags(array $tags): ?object
    {
        $clean = [];
        foreach ($tags as $name => $value) {
            $name = (string) $name;
            if ($name === '' || $value === null || count($clean) >= self::TAGS_MAX) {
                continue;
            }
            $value = is_bool($value) ? ($value ? 'true' : 'false') : (string) $value;
            $value = $this->redactor->named($name, mb_substr($value, 0, self::TAG_VALUE_MAX * 2));
            $clean[$this->clean($name, self::TAG_NAME_MAX)] = $this->clean($value, self::TAG_VALUE_MAX);
        }

        // An object, because an array with numeric names would become a list.
        return $clean === [] ? null : (object) $clean;
    }

    /** Redacts, removes characters that can't be stored, and limits the length. */
    private function clean(string $text, int $max): string
    {
        // Cut long text first so that redaction stays fast, leaving enough
        // that a secret at the end is still recognizable.
        $text = $this->redactor->text(mb_substr($text, 0, $max * 2, 'UTF-8'));

        return mb_substr(str_replace("\0", '', $text), 0, $max, 'UTF-8');
    }

    private function label(string $text): string
    {
        return $this->clean($text, self::LABEL_MAX);
    }
}
