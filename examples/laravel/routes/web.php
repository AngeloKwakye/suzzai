<?php

use App\Jobs\SendReceipt;
use Illuminate\Support\Facades\Route;
use Suzzai\Laravel\Facades\Suzzai;

Route::get('/', fn () => 'Open /payments/42 to cause an error, or /receipts/42 to make a job fail.');

Route::get('/payments/{id}', function (string $id) {
    Suzzai::setTag('payment', $id);
    throw new RuntimeException('Could not reach postgres://shop:not-a-real-password@db/shop');
});

Route::get('/receipts/{id}', function (string $id) {
    SendReceipt::dispatch($id);

    return 'Sent.';
});
