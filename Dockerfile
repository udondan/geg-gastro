# Runs a static geg-gastro binary on Alpine. By default it is built from the
# source; releases pass `--build-arg BINARY=prebuilt` and copy the musl
# binaries of the release from dist/<arch>/geg-gastro, so no Rust is compiled
# under emulation. `--build-arg PROFILE=dev` builds without optimizations, in
# a fraction of the time.
ARG BINARY=source

FROM rust:1.100-alpine@sha256:18f976945a72e7862f00f6aa3b3c96e4abb0db4316dbb098498b0eb1b936c915 AS source

# aws-lc-rs needs a C compiler and the musl headers.
RUN apk add --no-cache musl-dev

ARG PROFILE=release
WORKDIR /src
COPY . .
# Cargo writes the profile dev to target/debug.
RUN cargo build --profile "$PROFILE" --locked -p geg-gastro \
    && dir=$([ "$PROFILE" = dev ] && echo debug || echo "$PROFILE") \
    && cp "target/$dir/geg-gastro" /usr/local/bin/geg-gastro


FROM scratch AS prebuilt
ARG TARGETARCH
COPY dist/${TARGETARCH}/geg-gastro /usr/local/bin/geg-gastro


# BuildKit only builds the stage that is used.
FROM ${BINARY} AS binary


FROM alpine:3.25@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc

LABEL com.docker.desktop.mcp="true"
LABEL com.docker.desktop.mcp.name="geg-gastro"
# Proves to the MCP Registry that this image belongs to the server of
# crates/geg-gastro/server.json.
LABEL io.modelcontextprotocol.server.name="io.github.udondan/geg-gastro"

# apk upgrade pulls fixes for Alpine packages released after the base image.
# The state directory exists, owned by geg-gastro, so that a new volume
# mounted there takes its owner and mode (see README, section Docker).
RUN apk upgrade --no-cache && adduser -D -u 10001 geg-gastro \
    && install -d -o geg-gastro -g geg-gastro -m 700 \
        /home/geg-gastro/.local \
        /home/geg-gastro/.local/state \
        /home/geg-gastro/.local/state/geg-gastro
COPY --from=binary /usr/local/bin/geg-gastro /usr/local/bin/geg-gastro
USER 10001
WORKDIR /home/geg-gastro

# The image has no keychain. The portal login comes from GEG_GASTRO_USERNAME
# and GEG_GASTRO_PASSWORD. Without them the server starts, but every tool
# answers credentials_missing.

# `docker run udondan/geg-gastro <command>` runs the CLI; without a command
# the image starts the MCP server, which is what the Docker MCP Toolkit
# expects.
ENTRYPOINT ["geg-gastro"]
CMD ["mcp"]
