FROM rust:1.97.1-trixie@sha256:b1b3c9c0d921d7fa0a6d1f9ec7e4eab87f8c8ec97644c3d791450f131dec813f AS chef

WORKDIR /usr/local/src/calada-api

RUN cargo install cargo-chef --version 0.1.77 --locked

FROM chef AS planner

COPY . .
RUN cargo chef prepare --recipe-path recipe.json --bin calada-api

FROM chef AS builder

ENV SQLX_OFFLINE=true

COPY --from=planner /usr/local/src/calada-api/recipe.json recipe.json
RUN cargo chef cook --release --locked --recipe-path recipe.json --bin calada-api

COPY . .
RUN cargo build --release --locked --bin calada-api

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS runtime

WORKDIR /

COPY --from=builder /usr/local/src/calada-api/target/release/calada-api /usr/local/bin/

USER 65532:65532

EXPOSE 4200

ENTRYPOINT ["calada-api"]
CMD ["serve"]
