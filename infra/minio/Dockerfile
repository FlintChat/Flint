# syntax=docker/dockerfile:1.7
FROM busybox:1.37.0-musl@sha256:f6a95d611e0a8780fabdb2aec43e31275b2720dfefa3e41b16835bfc42454478 AS bootstrap-tools
RUN mkdir /seed && touch /seed/.orbitchat-volume

FROM cgr.dev/chainguard/minio@sha256:28f164c066f5ed71e8735361910308da83c38782dd239e9a1218f515063a4f9c AS storage
COPY --from=bootstrap-tools /bin/busybox /usr/local/bin/busybox
# Docker initializes new named volumes from this directory. Existing data keeps its ownership.
COPY --from=bootstrap-tools --chown=65532:65532 /seed/ /data/

FROM cgr.dev/chainguard/minio-client@sha256:58b0008d2ad5b459cd384453030c8348b4002f592c3f85bb32e71f5e20b6538d AS bootstrap
COPY --from=bootstrap-tools /bin/busybox /usr/local/bin/busybox
ENV MC_CONFIG_DIR=/tmp/.mc
