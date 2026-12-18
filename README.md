# laravel-rust-infinispan

[![CI](https://github.com/marciopaiva/laravel-rust-infinispan/actions/workflows/ci.yml/badge.svg)](https://github.com/marciopaiva/laravel-rust-infinispan/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/laravel-rust-infinispan.svg)](https://crates.io/crates/laravel-rust-infinispan)
[![docs.rs](https://docs.rs/laravel-rust-infinispan/badge.svg)](https://docs.rs/laravel-rust-infinispan)
[![MSRV](https://img.shields.io/crates/msrv/laravel-rust-infinispan.svg)](https://crates.io/crates/laravel-rust-infinispan)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

[Infinispan](https://infinispan.org) cache and session drivers for
[Laravel for Rust](https://laravel.com/rust), over the Hot Rod binary
protocol.

This is a community package. It is not affiliated with or endorsed by
Laravel. It talks to Infinispan through
[`hotrod-protocol`](https://crates.io/crates/hotrod-protocol), a pure Rust
Hot Rod client, so there is no C library or JVM to install.

## Install

```shell
cargo add laravel-rust-infinispan
```

Register the service provider in `src/app.rs`:

```rust
use laravel::Application;

Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_rust_infinispan::InfinispanServiceProvider);
    })
```

Then select the drivers in `.env`:

```ini
CACHE_STORE=infinispan
SESSION_DRIVER=infinispan

INFINISPAN_SERVERS=127.0.0.1:11222
INFINISPAN_USERNAME=admin
INFINISPAN_PASSWORD=secret
```

The provider adds a cache store named `infinispan`, registers the
`infinispan` cache and session drivers, and binds one shared client that
both use. Nothing connects until the first cache or session operation, so
installing the provider costs nothing for an application that selects
other drivers.

## Supported servers

Every release is tested against Infinispan 14.0, 15.0, 15.1, 15.2, 16.0 and
16.3. The drivers use only core Hot Rod operations, so they behave the same
on all of them.

`hotrod-protocol` itself supports Infinispan 15.0 and newer
([ADR 0028](https://github.com/marciopaiva/infinispan-hotrod-rs/blob/main/docs/adr/0028-supported-server-versions.md)):
some of its other features need them. The core operations these drivers
call work on 14.0 too, which is why 14.0 stays in this package's tests.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `INFINISPAN_SERVERS` | `127.0.0.1:11222` | Seed servers as `host:port`, separated by commas. The client discovers the rest of a cluster and routes each key to the node that owns it. |
| `INFINISPAN_USERNAME` | not set | Without it, the client does not authenticate. |
| `INFINISPAN_PASSWORD` | not set | Required when a username is set. |
| `INFINISPAN_SASL_MECHANISM` | `SCRAM-SHA-512` | `SCRAM-SHA-512`, `SCRAM-SHA-256`, `DIGEST-SHA-256`, `PLAIN` or `EXTERNAL`. Use `PLAIN` only over TLS. `EXTERNAL` takes the user from the client certificate: it needs `INFINISPAN_TLS`, `INFINISPAN_TLS_CERT` and `INFINISPAN_TLS_KEY`, and ignores the username and password. |
| `INFINISPAN_CACHE` | `laravel-cache` | The cache the cache store uses. |
| `INFINISPAN_SESSION_CACHE` | `laravel-sessions` | The cache the session driver uses. |
| `INFINISPAN_LOCK_CACHE` | `laravel-locks` | The cache the cache store keeps atomic locks in. |
| `INFINISPAN_TLS` | `false` | Connect over TLS. |
| `INFINISPAN_TLS_SERVER_NAME` | the first seed's host | The name the server certificate must carry. |
| `INFINISPAN_TLS_CA` | not set | A PEM file with the CA certificates to trust. Without it, the operating system's trust store is used. |
| `INFINISPAN_TLS_CERT` | not set | A PEM file with the client certificate chain, for a server that asks for one. |
| `INFINISPAN_TLS_KEY` | not set | A PEM file with the private key of `INFINISPAN_TLS_CERT`. Set both or neither. |
| `INFINISPAN_INTELLIGENCE` | `hash_distribution_aware` | `basic` sends every request to `INFINISPAN_SERVERS`; see below. |

With the server in a container under Docker Desktop on macOS or Windows,
Podman without root, or WSL, set `INFINISPAN_INTELLIGENCE=basic`. The
server announces the container's own address, which the application
cannot reach, and without `basic` some operations wait for the timeout.
The server then forwards each request to the node that owns the key,
which costs one more network hop.

All three caches must exist on the server, and each must be its own:
`cache:flush` clears the whole cache store cache, while Laravel keeps
locks held and users logged in across a flush. A minimal server
configuration:

```xml
<local-cache name="laravel-cache"/>
<local-cache name="laravel-sessions"/>
<local-cache name="laravel-locks"/>
```

Use `distributed-cache` instead of `local-cache` on a cluster.

An application can change any setting after the environment is read:

```rust
use laravel_rust_infinispan::InfinispanConfig;

Application::configure()
    .with_config(|config, _| {
        config.section_mut::<InfinispanConfig>().cache = "my-cache".to_owned();
    })
```

## What is supported

| Laravel feature | Supported | How |
| --- | --- | --- |
| `get`, `put`, `forget`, `flush` | Yes | Hot Rod `get`, `put` with a lifespan, `remove`, `clear` |
| `add` | Yes | `putIfAbsent`, atomic on the server |
| `increment`, `decrement` | Yes | A versioned read and a versioned replace, retried on conflict. The value keeps its expiry. |
| `many`, `put_many` | Yes | `getAll`, `putAll` |
| `touch` | Yes | A versioned replace with the new lifespan |
| Rate limiting (`compare_and_swap`) | Yes | A versioned replace, or `putIfAbsent` for a missing key |
| Atomic locks (`cache::lock`) | Yes | `putIfAbsent` with the lock's duration as the lifespan, so an abandoned lock expires. Release and refresh check the owner and write in one versioned step. |
| Sessions | Yes | Like the `redis` driver: each write sets the session lifetime as the lifespan, and a session destroyed during a request stays destroyed. |

Values expire on the server, so neither the cache store nor the session
driver needs pruning or garbage collection.

Two details differ from the `redis` store:

- Hot Rod lifespans count whole seconds, so a TTL with a fraction of a
  second rounds up. A value never expires before its TTL.
- Incrementing keeps a value's expiry by measuring the time left from the
  creation time the server reports, against the application's clock. Clock
  skew between the two moves that expiry by the same amount.

## Testing

```shell
cargo test
```

The tests that need a real server are ignored by default. CI runs them
in Docker against every supported server series. Run them locally the
same way; `INFINISPAN_VERSION` picks the server, 15.1 by default:

```shell
INFINISPAN_VERSION=16.3 ci/infinispan/setup.sh
cargo test --test live_server -- --ignored
ci/infinispan/teardown.sh
```

## Questions and bug reports

Ask questions in the
[Discussions](https://github.com/marciopaiva/infinispan-hotrod-rs/discussions)
of the source repository, shared by every Infinispan package here.
Report bugs in this package as [issues](https://github.com/marciopaiva/laravel-rust-infinispan/issues).

## License

Dual licensed under MIT or Apache-2.0, at your option. See `LICENSE-MIT`
and `LICENSE-APACHE`.
