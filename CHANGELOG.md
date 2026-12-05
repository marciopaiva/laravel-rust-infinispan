# Changelog

All notable changes to `laravel-rust-infinispan` are documented here. The
format follows [Keep a Changelog](https://keepachangelog.com/en/1.0.0/), and
versioning follows [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-05

### Added

- The `infinispan` cache driver, with atomic `add`, `increment`,
  `compare_and_swap` (rate limiting) and `touch`, and bulk `many` and
  `put_many`.
- The `infinispan` session driver.
- `InfinispanServiceProvider`, which reads `InfinispanConfig` from the
  environment, adds an `infinispan` cache store, and binds one shared
  `Infinispan` client for both drivers.
