<?php

namespace Suzzai\Laravel\Tests;

use Error;
use Exception;
use GuzzleHttp\Exception\ConnectException;
use GuzzleHttp\Psr7\Request;
use GuzzleHttp\Psr7\Response;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Bus\Dispatchable;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Queue\Events\Looping;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Event;
use Illuminate\Support\Facades\Exceptions;
use Illuminate\Support\Facades\Route;
use LogicException;
use RuntimeException;
use Suzzai\Laravel\Facades\Suzzai;
use Suzzai\Laravel\Transport;

final class CaptureTest extends TestCase
{
    public function test_reports_a_failed_request_after_the_response(): void
    {
        Route::get('orders/{order}', function (string $order) {
            Suzzai::setTag('order', $order);
            Suzzai::setTag('db_password', 'hunter2');
            Suzzai::setUserContext(7);
            throw new RuntimeException(
                'no connection to postgres://app:hunter2@db/x',
                previous: new Exception('password=hunter2'),
            );
        });

        $this->get('orders/5?token=hunter2', ['X-Request-Id' => 'r1'])->assertStatus(500);

        [$event] = $this->sent();
        $this->assertSame('exception', $event['type']);
        $this->assertSame('RuntimeException', $event['exception']['type']);
        $this->assertSame('no connection to postgres://app:[redacted]@db/x', $event['exception']['message']);
        $this->assertStringContainsString('Caused by: Exception: password=[redacted]', $event['exception']['stack_trace']);
        $this->assertSame(['method' => 'GET', 'path' => '/orders/{order}', 'request_id' => 'r1'], $event['request']);
        $this->assertSame(['order' => '5', 'db_password' => '[redacted]'], $event['tags']);
        $this->assertSame(['id' => '7'], $event['user']);
        $this->assertSame('Shop', $event['service']['name']);
        $request = $this->requests[0]['request'];
        $this->assertStringNotContainsString('hunter2', (string) $request->getBody());
        $this->assertSame('https://suzzai.test/api/v1/ingest/batch', (string) $request->getUri());
        $this->assertSame('Bearer szi_test', $request->getHeaderLine('Authorization'));
    }

    public function test_keeps_requests_apart(): void
    {
        Route::get('first', fn () => Suzzai::setTag('only', 'first'));
        Route::get('second', fn () => throw new Exception('x'));
        $this->get('first');
        $this->app->forgetScopedInstances();
        $this->get('second');
        $this->assertArrayNotHasKey('tags', $this->sent()[0]);
    }

    public function test_skips_what_laravel_does_not_report(): void
    {
        Route::get('forbidden', fn () => abort(403));
        $this->get('forbidden')->assertForbidden();
        $this->get('missing')->assertNotFound();
        $this->assertSame([], $this->requests);
    }

    public function test_does_not_reveal_query_values_or_arguments(): void
    {
        config(['database.default' => 'testing']);
        try {
            DB::select('select * from missing where email = ?', ['ama@example.com']);
        } catch (Exception $exception) {
            report($exception);
        }
        try {
            (function (string $argument) {
                throw new Error('x');
            })('hunter2');
        } catch (Error $error) {
            report($error);
        }
        Suzzai::flush();
        $this->assertCount(2, $this->sent());
        $body = (string) $this->requests[0]['request']->getBody();
        $this->assertStringContainsString('email = ?', $body);
        $this->assertStringNotContainsString('ama@example.com', $body);
        $this->assertStringNotContainsString('hunter2', $body);
    }

    public function test_reports_a_failed_job_once(): void
    {
        config(['queue.default' => 'sync']);
        try {
            FailingJob::dispatch();
            $this->fail('The job did not fail.');
        } catch (LogicException $exception) {
            report($exception);
        }
        Event::dispatch(new Looping('sync', 'default'));

        [$event] = $this->sent();
        $this->assertCount(1, $this->sent());
        $this->assertSame('job_failure', $event['type']);
        $this->assertSame(FailingJob::class, $event['job']['name']);
        $this->assertSame('LogicException', $event['exception']['type']);
    }

    public function test_sends_messages_and_skips_ignored_exceptions(): void
    {
        config(['suzzai.ignore' => [LogicException::class]]);
        $this->app->forgetScopedInstances();
        Suzzai::captureException(new LogicException('ignored'));
        Suzzai::captureMessage('');
        Suzzai::captureMessage("half \xf0\x9f and \0 null", 'nonsense', ['0' => 'zero', 'on' => true]);
        Suzzai::captureException(new class(str_repeat('💥', 20_000)) extends Exception {});
        Suzzai::flush();

        $events = $this->sent();
        $this->assertCount(2, $events);
        $this->assertSame('info', $events[0]['severity']);
        $this->assertSame(['0' => 'zero', 'on' => 'true'], $events[0]['tags']);
        $this->assertSame('Exception@anonymous', $events[1]['exception']['type']);
    }

    public function test_keeps_events_while_the_server_is_down(): void
    {
        Suzzai::captureMessage('x');
        $this->server->reset();
        $this->server->append(
            new ConnectException('refused', new Request('POST', '/')),
            new Response(429, ['Retry-After' => '1']),
            new Response(202, [], '{}'),
        );
        $this->assertFalse(Suzzai::flush());
        $this->assertFalse(Suzzai::flush());
        $this->assertCount(1, $this->requests, 'It pauses instead of trying again at once.');
        $this->assertSame(['[suzzai] Could not send events: no connection to the server.'], $this->problems);
    }

    public function test_tries_again_after_the_wait_the_server_asks_for(): void
    {
        Suzzai::captureMessage('x');
        $this->server->reset();
        $this->server->append(new Response(429, ['Retry-After' => '1']), new Response(202, [], '{}'));
        $this->assertFalse(Suzzai::flush());
        usleep(2_000_000);
        $this->assertTrue(Suzzai::flush());
        $this->assertCount(2, $this->requests);
    }

    public function test_gives_up_when_refused_and_never_follows_redirects(): void
    {
        foreach ([401, 302] as $status) {
            Suzzai::captureMessage('x');
            $this->server->reset();
            $this->server->append(new Response($status, ['Location' => 'https://elsewhere.test']));
            $this->assertTrue(Suzzai::flush());
        }
        $this->assertCount(2, $this->requests);
        $this->assertCount(2, $this->problems);
    }

    public function test_limits_memory(): void
    {
        for ($i = 0; $i < 500; $i++) {
            Suzzai::captureMessage('x');
        }
        Suzzai::flush();
        $this->assertCount(100, $this->sent());
        $this->assertCount(1, $this->problems);
    }

    public function test_does_nothing_without_a_key(): void
    {
        config(['suzzai.api_key' => null]);
        $this->app->forgetScopedInstances();
        Suzzai::captureException(new Exception('x'));
        $this->assertTrue(Suzzai::flush());
        $this->assertSame([], $this->requests);
        $this->artisan('suzzai:test')->assertFailed();
    }

    public function test_the_test_command_says_whether_it_worked(): void
    {
        $this->artisan('suzzai:test')->assertSuccessful();
        $this->assertCount(1, $this->sent());

        $this->app->make(Transport::class);
        $this->server->reset();
        $this->server->append(new Response(401));
        $this->artisan('suzzai:test')->expectsOutputToContain('401')->assertFailed();
    }

    public function test_leaves_laravels_own_reporting_alone(): void
    {
        Exceptions::fake();
        Route::get('x', fn () => throw new Exception('x'));
        $this->get('x');
        Exceptions::assertReported(Exception::class);
    }
}

final class FailingJob implements ShouldQueue
{
    use Dispatchable, Queueable;

    public function handle(): void
    {
        throw new LogicException('job broke');
    }
}
