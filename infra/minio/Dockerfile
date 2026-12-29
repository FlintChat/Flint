# syntax=docker/dockerfile:1.7
FROM busybox:1.38.0-musl@sha256:d08c8fa1bd2ff48a2e28bab531d5076edf66eed42730a526557206210ebe529c AS bootstrap-tools
RUN mkdir /seed && touch /seed/.orbitchat-volume

FROM cgr.dev/chainguard/minio@sha256:e8f093ed06f689c29bc6eb714971b0ccbf9134b564a8dea129df3d7acfad55ab AS storage
COPY --from=bootstrap-tools /bin/busybox /usr/local/bin/busybox
# Docker initializes new named volumes from this directory. Existing data keeps its ownership.
COPY --from=bootstrap-tools --chown=65532:65532 /seed/ /data/

FROM cgr.dev/chainguard/minio-client@sha256:58b0008d2ad5b459cd384453030c8348b4002f592c3f85bb32e71f5e20b6538d AS bootstrap
COPY --from=bootstrap-tools /bin/busybox /usr/local/bin/busybox
ENV MC_CONFIG_DIR=/tmp/.mc
