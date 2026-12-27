# syntax=docker/dockerfile:1.7
FROM busybox:1.37.0-musl@sha256:f6a95d611e0a8780fabdb2aec43e31275b2720dfefa3e41b16835bfc42454478 AS bootstrap-tools
RUN mkdir /seed && touch /seed/.orbitchat-volume

FROM cgr.dev/chainguard/minio@sha256:28f164c066f5ed71e8735361910308da83c38782dd239e9a1218f515063a4f9c AS storage
COPY --from=bootstrap-tools /bin/busybox /usr/local/bin/busybox
# Docker initializes new named volumes from this directory. Existing data keeps its ownership.
COPY --from=bootstrap-tools --chown=65532:65532 /seed/ /data/

FROM cgr.dev/chainguard/minio-client@sha256:6bca8665beeac562caf45207060372e49e24b60a94eded2107d78a10345852c3 AS bootstrap
COPY --from=bootstrap-tools /bin/busybox /usr/local/bin/busybox
ENV MC_CONFIG_DIR=/tmp/.mc
