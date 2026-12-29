# Contributing

Thank you for helping with suzzai. Bug reports, ideas, documentation and code are all welcome.

## Send a change

1. Fork the repository and create a branch.
2. Make your change and add tests for it.
3. Run `make check`.
4. Open a pull request that says what changed and why.

For a large change, open an issue first so we can agree on the approach before you spend time on it.

There is nothing to sign. You keep the copyright to your work, and it is covered by the license of the part you change: [AGPL-3.0](LICENSE) for the server and dashboard, and MIT for `packages/` and `examples/`. Because we ask for no other rights, nobody, including us, can move your work into a closed product. [Editions](docs/EDITIONS.md) explains how paid features stay separate.

## Set up

You need Docker, Node.js 22.12 or later, and pnpm 10. Rust runs in a container, so you don't have to install it. To change the Laravel SDK, you also need PHP 8.2 or later and Composer.

```sh
pnpm install
make dev      # http://localhost:8080, with hot reload for the dashboard
make check    # everything CI runs, except the Laravel SDK and the smoke test
make check-laravel
make fmt      # format all code
```

If port 8080 is taken, use `SUZZAI_PORT=8090 make dev`. Restart the `rust` container after changing server code:

```sh
docker compose -f compose.dev.yml restart rust
```

`./deploy/smoke-test.sh` builds the production image and tests a fresh self-hosted installation. Add `express laravel` to also send events from the [example applications](examples).

## Conventions

- Change the database only by adding a migration in `crates/suzzai-db/migrations`. Never edit one that has been released.
- Build dashboard pages from vael-ui components, in `apps/dashboard/src/pages`.
- Change the event format or redaction rules in `packages/contracts` first, then in the server and both SDKs.
- Test failure paths and access rules as well as the happy path.
- Record significant design changes in `docs/DECISIONS.md`.
- Never commit secrets, including in tests and screenshots.
