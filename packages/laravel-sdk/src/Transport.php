<?php

namespace Suzzai\Laravel;

use Closure;
use GuzzleHttp\Client;
use GuzzleHttp\ClientInterface;
use GuzzleHttp\Exception\ConnectException;
use Throwable;

/**
 * Holds events until it is safe to send them, which is after the response or
 * between jobs. Nothing here throws, and memory use is bounded.
 */
final class Transport
{
    private const MAX_EVENTS = 100;

    private const BATCH_BYTES = 900_000;

    private const PAUSE_SECONDS = 30;

    /** @var list<string> */
    private array $queue = [];

    private int $pausedUntil = 0;

    /** @var array<string, true> */
    private array $reported = [];

    private ?string $problem = null;

    private readonly ClientInterface $http;

    /** @param Closure(string): void $report Receives problems with sending */
    public function __construct(
        private readonly string $apiKey,
        private readonly string $endpoint,
        private readonly float $timeout,
        private readonly Closure $report,
        ?ClientInterface $http = null,
    ) {
        // Not Laravel's client, so that `Http::fake()` and its events only see
        // the application's own requests.
        $this->http = $http ?? new Client;
    }

    /** @param array<string, mixed> $event */
    public function add(array $event): void
    {
        if (count($this->queue) >= self::MAX_EVENTS) {
            $this->report('Too many events are waiting, so new ones are being dropped.');

            return;
        }
        $this->queue[] = json_encode($event, JSON_THROW_ON_ERROR | JSON_INVALID_UTF8_SUBSTITUTE | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE);
    }

    /**
     * Sends waiting events once and returns whether none are left. If the
     * server can't take them now, they stay for the next call, which a queue
     * worker makes after a pause. A web request has no next call.
     */
    public function flush(): bool
    {
        while ($this->queue !== [] && time() >= $this->pausedUntil) {
            $batch = $this->takeBatch();
            $pause = $this->send($batch);
            if ($pause !== null) {
                $this->queue = [...$batch, ...$this->queue];
                $this->pausedUntil = time() + $pause;
            }
        }

        return $this->queue === [];
    }

    public function problem(): ?string
    {
        return $this->problem;
    }

    public function report(string $problem): void
    {
        $this->problem = $problem;
        if (isset($this->reported[$problem])) {
            return;
        }
        $this->reported[$problem] = true;
        try {
            ($this->report)("[suzzai] {$problem}");
        } catch (Throwable) {
            // The application's log is broken, which is not ours to report.
        }
    }

    /** @return list<string> */
    private function takeBatch(): array
    {
        $bytes = 0;
        $count = 0;
        foreach ($this->queue as $event) {
            $bytes += strlen($event);
            if ($count > 0 && $bytes > self::BATCH_BYTES) {
                break;
            }
            $count++;
        }

        return array_splice($this->queue, 0, $count);
    }

    /**
     * Returns how many seconds to wait before trying again, or null when done.
     *
     * @param  list<string>  $batch
     */
    private function send(array $batch): ?int
    {
        try {
            $response = $this->http->request('POST', rtrim($this->endpoint, '/').'/api/v1/ingest/batch', [
                'headers' => [
                    'Authorization' => "Bearer {$this->apiKey}",
                    'Content-Type' => 'application/json',
                ],
                'body' => '{"events":['.implode(',', $batch).']}',
                'http_errors' => false,
                // Following a redirect could hand the key to another server.
                'allow_redirects' => false,
                'connect_timeout' => min(1, $this->timeout),
                'timeout' => $this->timeout,
            ]);
            $status = $response->getStatusCode();
            if ($status >= 200 && $status < 300) {
                $body = json_decode((string) $response->getBody(), true);
                $rejected = is_array($body) ? ($body['rejected'][0]['message'] ?? null) : null;
                if (is_string($rejected)) {
                    $this->report("The server rejected an event: {$rejected}");
                }

                return null;
            }
            $this->report("Could not send events: the server responded with status {$status}.");
            if ($status !== 429 && $status < 500) {
                return null;
            }

            $wait = $response->getHeaderLine('Retry-After');

            return ctype_digit($wait) ? max(1, min((int) $wait, 300)) : self::PAUSE_SECONDS;
        } catch (ConnectException) {
            $this->report('Could not send events: no connection to the server.');

            return self::PAUSE_SECONDS;
        } catch (Throwable $error) {
            $this->report('Could not send events: '.$error::class);

            return self::PAUSE_SECONDS;
        }
    }
}
