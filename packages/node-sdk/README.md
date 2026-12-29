# suzzai for Node.js

Reports errors from Node.js applications to your suzzai server. It has no dependencies and needs Node.js 20.19 or later.

> Not on npm yet. Until the first release, build it from this repository: run `pnpm install && pnpm build:sdk`, then add the `packages/node-sdk` folder to your application.

## Set up

Create an SDK key on your application's page in suzzai, then start the SDK before the rest of your application:

```js
import { Suzzai } from "@suzzai/node";

export const suzzai = new Suzzai({
  apiKey: process.env.SUZZAI_API_KEY,
  endpoint: process.env.SUZZAI_ENDPOINT,
  service: "shop",
  release: "1.4.0",
});
suzzai.initialize();
```

Without a key and an endpoint, the SDK does nothing. Errors that nothing catches are reported, and the process still exits as usual.

### Express

```js
import { errorHandler, requestHandler } from "@suzzai/node";

app.use(requestHandler(suzzai)); // before your routes
// your routes
app.use(errorHandler(suzzai)); // after your routes, before your error handler
```

Errors with a 4xx status are not reported.

## Use

```js
suzzai.captureException(error, { tags: { payment: "42" } });
suzzai.captureMessage("The payment provider is slow", "warning");
suzzai.setTag("region", "eu");
suzzai.setUserContext({ id: user.id });

await suzzai.close(); // when shutting down: sends what is waiting
```

In a request handled by Express, tags and the user apply to that request only.

## Options

| Option             | Default        | Purpose                                                                |
| ------------------ | -------------- | ---------------------------------------------------------------------- |
| `enabled`          | `true`         | Turn the SDK off                                                       |
| `capture.uncaught` | `true`         | Report errors that nothing catches                                     |
| `capture.requests` | `true`         | Add the method and route to errors in requests                         |
| `sampleRate`       | `1`            | The share of events to send, from 0 to 1                               |
| `ignore`           |                | Skip errors whose `Type: message` contains a text or matches a pattern |
| `redact`           |                | Patterns for more text to remove                                       |
| `beforeSend`       |                | Change an event, or return `null` to drop it                           |
| `maxQueueSize`     | `250`          | How many events to hold in memory. When full, new ones are dropped.    |
| `flushIntervalMs`  | `1000`         | How long to collect events before sending them                         |
| `timeoutMs`        | `5000`         | How long one request to suzzai may take                                |
| `onProblem`        | `console.warn` | Receives problems with the SDK itself                                  |

## What it sends

The error's type, message and stack trace, the request's method and route, and the tags and user ID you set. It never collects request bodies, headers, cookies or query strings, except `X-Request-Id`.

Passwords, tokens, keys and card numbers are removed from text before sending. This works by recognizing patterns, so it can miss a secret in an unusual form. Use `redact` or `beforeSend` for formats of your own.
