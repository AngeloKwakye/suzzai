FROM node:22-alpine AS dashboard
WORKDIR /src
RUN npm install --global pnpm@10.34.3
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/dashboard/package.json apps/dashboard/
RUN pnpm install --frozen-lockfile
COPY apps/dashboard apps/dashboard
RUN pnpm build

FROM rust:1-slim-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY --from=dashboard /src/apps/dashboard/dist apps/dashboard/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,id=suzzai-target-bookworm,target=/src/target \
    cargo build --release --locked --bin suzzai && cp target/release/suzzai /suzzai

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=server /suzzai /usr/local/bin/suzzai
COPY LICENSE /LICENSE
ENV SUZZAI_LISTEN_ADDR=0.0.0.0:8080 SUZZAI_LOG_FORMAT=json
EXPOSE 8080
ENTRYPOINT ["suzzai"]
CMD ["serve"]
