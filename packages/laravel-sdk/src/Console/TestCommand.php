<?php

namespace Suzzai\Laravel\Console;

use Illuminate\Console\Command;
use Suzzai\Laravel\Suzzai;

final class TestCommand extends Command
{
    protected $signature = 'suzzai:test';

    protected $description = 'Send a test event to suzzai';

    public function handle(Suzzai $suzzai): int
    {
        if (! $suzzai->isEnabled()) {
            $this->error('suzzai is off. Set SUZZAI_API_KEY and SUZZAI_ENDPOINT.');

            return self::FAILURE;
        }
        $suzzai->captureMessage('Test event from php artisan suzzai:test');
        if ($suzzai->flush() && $suzzai->problem() === null) {
            $this->info('Sent. Look for it on the events page of your application.');

            return self::SUCCESS;
        }
        $this->error($suzzai->problem() ?? 'The event could not be sent.');

        return self::FAILURE;
    }
}
