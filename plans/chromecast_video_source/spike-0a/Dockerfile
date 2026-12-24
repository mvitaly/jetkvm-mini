FROM rust:1.96.1-bookworm AS build
ARG CASTAWAY_COMMIT=4fd6ad11003c504427ad8b99809fb188fa744cd8
WORKDIR /src
RUN git init -q . \
 && git fetch -q --depth 1 https://github.com/schlarpc/castaway.git "$CASTAWAY_COMMIT" \
 && git checkout -q FETCH_HEAD \
 && rm rust-toolchain.toml \
 && sed -i 's|^members = \[|members = [\n    "crates/cast-capture",|' Cargo.toml
COPY cast-capture crates/cast-capture
ENV CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
RUN cargo build --release -p cast-capture

FROM debian:bookworm-slim
COPY --from=build /src/target/release/cast-capture /usr/local/bin/cast-capture
CMD ["cast-capture"]
