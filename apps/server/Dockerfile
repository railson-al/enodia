# Build from the repository root:
#   docker build -f apps/server/Dockerfile -t enodia-server .
FROM rust:1-slim-trixie AS build
# aws-lc, used by the SSH client of managed sessions, is built from source.
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p enodia-server

FROM debian:trixie-slim
RUN useradd --uid 10001 --no-create-home --shell /usr/sbin/nologin enodia \
 && install -d -o enodia -g enodia -m 700 /data
COPY --from=build /src/target/release/enodia-server /usr/local/bin/enodia-server
USER 10001
ENV ENODIA_DATA=/data ENODIA_LISTEN=0.0.0.0:8470
VOLUME /data
EXPOSE 8470
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s CMD ["enodia-server", "healthcheck"]
ENTRYPOINT ["enodia-server"]
