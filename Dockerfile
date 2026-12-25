FROM rust:1.100.0-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67 AS build
WORKDIR /build
COPY . .
RUN cargo build --release --locked && mkdir /data

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /build/target/release/sonad-api /usr/local/bin/sonad-api
COPY --from=build --chown=nonroot:nonroot /data /data
# Only a release has the files THIRD_PARTY_LICENSES*.html. The build also works without them.
COPY LICENSE THIRD_PARTY_LICENSES*.html /licenses/
LABEL org.opencontainers.image.source=https://github.com/s10/sonad-api-rs
ENV PUBLIC_ADDR=0.0.0.0:8083 INTERNAL_ADDR=0.0.0.0:9083 CACHE_FILE=/data/cache.sqlite
VOLUME /data
EXPOSE 8083 9083
ENTRYPOINT ["sonad-api"]
