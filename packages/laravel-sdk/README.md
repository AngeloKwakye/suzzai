# suzzai for Laravel

Reports exceptions and failed jobs from Laravel 12 and 13 to your suzzai server.

> Not on Packagist yet. Until the first release, download this repository and add its `packages/laravel-sdk` folder as a [path repository](https://getcomposer.org/doc/05-repositories.md#path), then run `composer require suzzai/laravel:@dev`.

## Set up

Create an SDK key on your application's page in suzzai, and add it to `.env`:

```ini
SUZZAI_API_KEY=szi_...
SUZZAI_ENDPOINT=https://suzzai.example.com
```

Then check that it works:

```sh
php artisan suzzai:test
```

That is all. Everything Laravel reports now goes to suzzai as well, and your logs stay as they are. Without a key and an endpoint, the SDK does nothing.

## Use

```php
use Suzzai\Laravel\Facades\Suzzai;

Suzzai::captureException($exception, ['payment' => '42']);
Suzzai::captureMessage('The payment provider is slow', 'warning');
Suzzai::setTag('region', 'eu');
Suzzai::setUserContext($user->id);
```

Tags and the user apply to the current request or job only.

## Options

To change more than the environment variables allow, run `php artisan vendor:publish --tag=suzzai-config`.

| Option | Variable | Default | Purpose |
|---|---|---|---|
| `enabled` | `SUZZAI_ENABLED` | `true` | Turn the SDK off |
| `service` | `SUZZAI_SERVICE` | The app's name | What to call the application in events |
| `release` | `SUZZAI_RELEASE` | | The version of your application |
| `sample_rate` | `SUZZAI_SAMPLE_RATE` | `1` | The share of events to send, from 0 to 1 |
| `timeout` | `SUZZAI_TIMEOUT` | `3` | How many seconds sending may take |
| `ignore` | | | Exception classes to skip |
| `redact` | | | Patterns for more text to remove |

## When it sends

After the response has gone to the visitor, between queued jobs, or at the end of a command. If the server can't be reached, queue workers and Octane try again later. A normal web request doesn't, so its events are lost.

An exception class with its own `report()` method bypasses Laravel's reporting. Call `Suzzai::captureException($this)` in that method to include it.

## What it sends

The exception's type, message and stack trace without arguments, the request's method and route, the name of a failed job, and the tags and user ID you set. It never collects request bodies, headers, cookies, query strings or the values in database queries, except `X-Request-Id`.

Passwords, tokens, keys and card numbers are removed from text before sending. This works by recognizing patterns, so it can miss a secret in an unusual form. Use `redact` for formats of your own.
