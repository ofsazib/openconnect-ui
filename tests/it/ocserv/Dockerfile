# The make it gateway (task 016): ocserv with password auth for the fixture user it-user, a
# self-signed certificate made at build time, and only the 10.217.66.0/24 route (no default
# route, no DNS). The base is pinned by its multi-arch index digest and the two packages by
# version. scripts/lib/dockerfile-pins.mjs (plan G6, run by scripts/tests/it-dockerfile.test.mjs)
# joins continued lines as Docker does and passes only the forms its header lists, for this
# file and the it-user.env it sources; a line continued with \ needs a space before the \ and
# a space or tab starting the next line.
FROM debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e
ARG OCSERV_VERSION=1.1.6-3
ARG OPENSSL_VERSION=3.0.22-1~deb12u2
RUN apt-get update \
    && apt-get install -y --no-install-recommends ocserv=${OCSERV_VERSION} openssl=${OPENSSL_VERSION} \
    && rm -rf /var/lib/apt/lists/*
RUN openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 3650 -subj /CN=ocui-it -addext subjectAltName=IP:127.0.0.1 -keyout /etc/ocserv/server-key.pem -out /etc/ocserv/server-cert.pem
COPY it-user.env /tmp/it-user.env
RUN . /tmp/it-user.env && printf %s\\n%s\\n $IT_PASSWORD $IT_PASSWORD | ocpasswd -c /etc/ocserv/ocpasswd $IT_USER && rm /tmp/it-user.env
COPY ocserv.conf /etc/ocserv/ocserv.conf
EXPOSE 443/tcp
# ocserv's main process stays root: it opens /dev/net/tun and configures each client's tun
# device; its workers drop to run-as-user nobody (ocserv.conf). The one semgrep exemption in
# this file; scripts/lib/dockerfile-pins.mjs allows it only here, for this rule, before CMD.
# nosemgrep: dockerfile.security.missing-user.missing-user
CMD ["ocserv", "--foreground", "-c", "/etc/ocserv/ocserv.conf"]
