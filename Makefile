CARGO = docker compose -f compose.dev.yml run --rm rust cargo

.PHONY: check check-rust check-dashboard dev fmt

check: check-rust check-dashboard

check-rust:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	$(CARGO) test --workspace --locked

check-dashboard:
	pnpm install --frozen-lockfile
	pnpm check
	pnpm build

fmt:
	$(CARGO) fmt --all
	pnpm format

# API and pages on http://localhost:8080, with hot reload from Vite.
dev:
	docker compose -f compose.dev.yml up -d --build
	pnpm dev
