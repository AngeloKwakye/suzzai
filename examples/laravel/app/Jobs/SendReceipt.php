<?php

namespace App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use RuntimeException;

final class SendReceipt implements ShouldQueue
{
    use Queueable;

    public function __construct(private readonly string $payment) {}

    public function handle(): void
    {
        throw new RuntimeException("No answer for {$this->payment}, api_key=not-a-real-key");
    }
}
