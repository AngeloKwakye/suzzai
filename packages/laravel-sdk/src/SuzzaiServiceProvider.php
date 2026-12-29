<?php

namespace Suzzai\Laravel;

use Illuminate\Contracts\Debug\ExceptionHandler;
use Illuminate\Contracts\Events\Dispatcher;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Exceptions\Handler;
use Illuminate\Queue\Events\JobFailed;
use Illuminate\Queue\Events\Looping;
use Illuminate\Queue\Events\WorkerStopping;
use Illuminate\Support\ServiceProvider;
use Suzzai\Laravel\Console\TestCommand;
use Throwable;

final class SuzzaiServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->mergeConfigFrom(__DIR__.'/../config/suzzai.php', 'suzzai');

        $this->app->singleton(Transport::class, fn (Application $app) => new Transport(
            (string) $app->make('config')->get('suzzai.api_key'),
            (string) $app->make('config')->get('suzzai.endpoint'),
            (float) $app->make('config')->get('suzzai.timeout'),
            fn (string $problem) => logger()->warning($problem),
        ));

        $this->app->scoped(Suzzai::class, function (Application $app) {
            $config = (array) $app->make('config')->get('suzzai');
            $enabled = ($config['enabled'] ?? false) && ($config['api_key'] ?? null) && ($config['endpoint'] ?? null);

            return new Suzzai(
                $app,
                $enabled ? $app->make(Transport::class) : null,
                new Redactor(array_values((array) ($config['redact'] ?? []))),
                $config,
            );
        });
    }

    public function boot(Dispatcher $events): void
    {
        $this->callAfterResolving(ExceptionHandler::class, function (ExceptionHandler $handler) {
            if ($handler instanceof Handler) {
                $handler->reportable(function (Throwable $exception): void {
                    app(Suzzai::class)->captureException($exception);
                });
            }
        });
        // This comes before Laravel reports the same exception, so the event
        // that gets sent is the one that names the job.
        $events->listen(JobFailed::class, function (JobFailed $event): void {
            app(Suzzai::class)->captureFailedJob($event->job, $event->exception);
        });

        $flush = function (): void {
            app(Suzzai::class)->flush();
        };
        // After the response, or at the end of a command.
        $this->app->terminating($flush);
        // Between jobs, and before a queue worker exits.
        $events->listen([Looping::class, WorkerStopping::class], $flush);
        // Fatal errors end the process without the above.
        $suzzai = fn () => $this->app->resolved(Transport::class) ? $this->app->make(Transport::class) : null;
        register_shutdown_function(fn () => $suzzai()?->flush());

        if ($this->app->runningInConsole()) {
            $this->publishes([__DIR__.'/../config/suzzai.php' => config_path('suzzai.php')], 'suzzai-config');
            $this->commands([TestCommand::class]);
        }
    }
}
