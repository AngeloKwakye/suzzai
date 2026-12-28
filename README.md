# suzzai

AI-assisted application monitoring and incident response that you can host yourself.

suzzai will capture errors from your applications, group them into incidents, investigate them with an AI model you choose, and notify the right engineer. People stay in control: suzzai suggests fixes and never applies them itself.

> **Status: early development.** The server, database migrations and a status page work. Accounts, SDKs, error capture, AI investigation and notifications are not built yet. See the [roadmap](docs/PRODUCT_ROADMAP.md).

## Run it

You need Docker with Compose.

```sh
cp .env.example .env    # then set POSTGRES_PASSWORD
docker compose up --build --detach --wait server
```

Open <http://localhost:8080>. If that port is taken, change `SUZZAI_PORT` in `.env`.

## How it is built

One Rust binary serves the API and the dashboard (Vue 3, [Inertia](https://inertiajs.com) and [vael-ui](https://vael-ui.dev)). PostgreSQL is the only other service. [Architecture](docs/ARCHITECTURE.md) explains the design, and [Decisions](docs/DECISIONS.md) the reasons behind it.

## Contributing

Contributions are welcome, and there is nothing to sign. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to get started. Report security problems privately, as described in [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE). [Editions](docs/EDITIONS.md) lists what is open source and what is planned as a paid product.
