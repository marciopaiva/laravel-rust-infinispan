# Changelog

All notable changes to `laravel-rust-infinispan` are documented here. The
format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and
versioning follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.5.2] - 2026-12-26

### Fixed

- `cache::put_many` with a repeated key keeps its last value, as
  Laravel's own stores do. It could keep any of them.

## [0.5.1] - 2026-12-26

### Fixed

- The first request of each application server after an Infinispan
  restart no longer fails when there is no other node to use. The fix is
  in `hotrod-protocol` 0.13.4, now the minimum.

## [0.5.0] - 2026-12-26

### Changed

- Require Laravel for Rust 0.5. The drivers needed no code change; an
  application on 0.3 stays on version 0.4 of this package.

## [0.4.0] - 2026-12-18

### Added

- `SCRAM-SHA-256` and `EXTERNAL` in `INFINISPAN_SASL_MECHANISM`, as
  `SaslMechanism::ScramSha256` and `SaslMechanism::External`. `EXTERNAL`
  takes the user from the client certificate, so it needs TLS and no
  username.
- `INFINISPAN_TLS_CERT` and `INFINISPAN_TLS_KEY`, as
  `InfinispanConfig::tls_cert` and `tls_key`: a client certificate for a
  server that asks for one.

### Changed

- `hotrod-protocol` 0.13.3 or later, which brings the two mechanisms and
  retries an operation on another node when a server answers that it is
  suspected or shutting down.
- `SaslMechanism` is `#[non_exhaustive]`, like `Intelligence`, so a later
  mechanism is not a breaking change. A `match` on it needs a wildcard
  arm, and building `InfinispanConfig` with a struct literal needs
  `..InfinispanConfig::default()`.

## [0.3.0] - 2026-12-12

### Added

- `INFINISPAN_INTELLIGENCE` and `InfinispanConfig::intelligence`. `basic`
  keeps the client to `INFINISPAN_SERVERS`, for a server in a container
  whose announced address the application cannot reach, as under Docker
  Desktop, Podman without root or WSL. Without it, some operations wait
  for the timeout.

### Changed

- Require Laravel for Rust 0.3. Its cache and session driver traits did
  not change, so the drivers work as before; an application on 0.2 stays
  on version 0.2 of this package.
- Require `hotrod-protocol` 0.12: per-cache topology, rustls on aws-lc-rs,
  and streaming and iteration fixes. `InfinispanConfig` has a new public
  field, so code that builds it with a struct literal needs
  `..InfinispanConfig::default()`.

## [0.2.2] - 2026-12-09

### Changed

- Require `hotrod-protocol` 0.9.2, which fixes listeners and query
  parameters on Infinispan 16. Nothing this package calls changed.
- Require `hotrod-protocol` 0.8.4 and build the client with its
  `HotRodClient::builder`, which resolves host names and authenticates
  before it returns. The package's own name resolution is gone. An
  unresolvable server is now reported as "Hot Rod server `host:port`
  does not resolve".
- Require `hotrod-protocol` 0.8.3, whose public types implement `Debug`.
  `InfinispanStore`, `InfinispanSessionStore` and `Infinispan` now derive
  it, so their `Debug` output names the caches they use. The password
  stays redacted.

## [0.2.1] - 2026-12-06

### Fixed

- `increment`, `decrement` and `touch` no longer fail with "kept changing
  while it was updated" when many writers update one key at once. Their
  compare-and-swap loop retried at once after a conflict, so writers that
  had just collided collided again; it now waits a short random time that
  grows with each attempt.

### Security

- `InfinispanConfig`'s `Debug` output no longer includes the password. It
  shows `<redacted>` when one is set, so a configuration printed into a
  log or an error report does not leak it. Every earlier release printed
  it in full.

## [0.2.0] - 2026-12-06

### Added

- Atomic locks, so `laravel::cache::lock` works on the `infinispan` store.
  Locks live in their own cache, `INFINISPAN_LOCK_CACHE` (default
  `laravel-locks`), because Laravel keeps locks held across a cache flush.
  `InfinispanStore::with_lock_cache` and `Infinispan::lock_cache` set it
  up outside the service provider.

### Changed

- **Breaking:** `InfinispanConfig` has a new public field, `lock_cache`. A
  struct literal that does not end in `..Default::default()` needs it.
- The server needs a third cache, `laravel-locks` by default, as soon as
  the application takes a lock. Nothing else changes for an application
  that never does.

## [0.1.0] - 2026-12-05

### Added

- The `infinispan` cache driver, with atomic `add`, `increment`,
  `compare_and_swap` (rate limiting) and `touch`, and bulk `many` and
  `put_many`.
- The `infinispan` session driver.
- `InfinispanServiceProvider`, which reads `InfinispanConfig` from the
  environment, adds an `infinispan` cache store, and binds one shared
  `Infinispan` client for both drivers.
