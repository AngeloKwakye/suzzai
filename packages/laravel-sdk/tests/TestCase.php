<?php

namespace Suzzai\Laravel\Tests;

use GuzzleHttp\Client;
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\HandlerStack;
use GuzzleHttp\Middleware;
use GuzzleHttp\Psr7\Response;
use Opis\JsonSchema\Validator;
use Psr\Http\Message\RequestInterface;
use Suzzai\Laravel\SuzzaiServiceProvider;
use Suzzai\Laravel\Transport;

abstract class TestCase extends \Orchestra\Testbench\TestCase
{
    /** @var array<int, array{request: RequestInterface, options: array<string, mixed>}> */
    protected array $requests = [];

    /** @var list<string> */
    protected array $problems = [];

    protected MockHandler $server;

    protected function getPackageProviders($app): array
    {
        return [SuzzaiServiceProvider::class];
    }

    protected function defineEnvironment($app): void
    {
        $app['config']->set('app.name', 'Shop');
        $app['config']->set('suzzai.api_key', 'szi_test');
        $app['config']->set('suzzai.endpoint', 'https://suzzai.test/');
        $app->singleton(Transport::class, fn () => $this->transport());
    }

    protected function transport(): Transport
    {
        $this->server = new MockHandler(array_fill(0, 20, new Response(202, [], '{}')));
        $stack = HandlerStack::create($this->server);
        $stack->push(Middleware::history($this->requests));

        return new Transport(
            'szi_test',
            'https://suzzai.test/',
            3,
            function (string $problem) {
                $this->problems[] = $problem;
            },
            new Client(['handler' => $stack]),
        );
    }

    /**
     * Events that were sent, each checked against the contract.
     *
     * @return list<array<string, mixed>>
     */
    protected function sent(): array
    {
        $schema = json_decode((string) file_get_contents(__DIR__.'/../../contracts/schemas/telemetry-event-v1.json'));
        $events = [];
        foreach ($this->requests as ['request' => $request]) {
            foreach (json_decode((string) $request->getBody())->events as $event) {
                $result = (new Validator)->validate($event, $schema);
                $this->assertTrue($result->isValid(), (string) $result->error());
                $events[] = json_decode((string) json_encode($event), true);
            }
        }

        return $events;
    }
}
