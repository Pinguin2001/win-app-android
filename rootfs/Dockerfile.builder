# Rootfs build environment (SPEC §8): Debian testing with mmdebstrap. Foreign architectures
# run through the host's qemu binfmt registration (F flag), so no qemu is needed in here.
# arch-test: foreign-architecture check; python3: mmdebstrap's tarfilter.
FROM debian:testing
RUN apt-get update \
 && apt-get install -y --no-install-recommends mmdebstrap zstd ca-certificates debian-archive-keyring arch-test python3 \
 && rm -rf /var/lib/apt/lists/*
