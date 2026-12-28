# Rust toolchain for contributors who do not have Rust installed.
FROM rust:1-slim-bookworm
RUN rustup component add clippy rustfmt
WORKDIR /src
