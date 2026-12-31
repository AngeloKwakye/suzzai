# suzzai

AI-assisted application monitoring and incident response that you can host yourself.

suzzai captures errors from your applications, groups them into incidents, investigates them with an AI model you choose, and tells your team in Slack or by email. People stay in control: suzzai suggests fixes and never applies them itself.

> **Status: early development.** You can invite people, register applications, collect errors from Node.js and Laravel, handle them as incidents, let an AI model investigate them, and get notified. The first release still needs hardening. See the [roadmap](docs/PRODUCT_ROADMAP.md).

## Run it

You need Docker with Compose.

```sh
cp .env.example .env    # then set POSTGRES_PASSWORD and SUZZAI_ENCRYPTION_KEY
docker compose up --build --detach --wait server worker
```

Open <http://localhost:8080> and create the first account. After that, people need an invitation to join. If the port is taken, change `SUZZAI_PORT` and `SUZZAI_PUBLIC_URL` in `.env`.

Then create an application and an SDK key, and add the SDK for [Node.js](packages/node-sdk) or [Laravel](packages/laravel-sdk) to your code. Other languages can use the [HTTP API](docs/TELEMETRY_SPEC.md). The SDKs aren't on npm or Packagist yet, so their guides explain how to use them from this repository.

[Issues and incidents](docs/INCIDENTS.md) explains how errors are grouped and when an incident opens. [AI investigation](docs/AI_INVESTIGATION.md) explains how to connect a model, such as Claude, GPT or one that runs on your own machine with Ollama, and what is sent to it. [Notifications](docs/NOTIFICATIONS.md) covers Slack and email.

If someone forgets their password, give them a new one:

```sh
docker compose exec server suzzai reset-password person@example.com
```

## How it is built

One Rust binary serves the API and the dashboard (Vue 3, [Inertia](https://inertiajs.com) and [vael-ui](https://vael-ui.dev)). PostgreSQL is the only other service. [Architecture](docs/ARCHITECTURE.md) explains the design, and [Decisions](docs/DECISIONS.md) the reasons behind it.

## Contributing

Contributions are welcome, and there is nothing to sign. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to get started. Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

suzzai is open source, and you can host it yourself for free.

- The server and dashboard are licensed under [AGPL-3.0](LICENSE). If you offer a modified version to others over a network, you must share your changes.
- Everything in [`packages/`](packages), including the SDKs, and in [`examples/`](examples) is licensed under MIT, so you can install it in any application.

[Editions](docs/EDITIONS.md) lists what is open source and what is planned as a paid product.
