<div align="center">

<img src="https://raw.githubusercontent.com/marciopaiva/laravel-rust-infinispan/main/docs/assets/logo.svg" width="96" alt="">

# laravel-rust-infinispan

**[Infinispan](https://infinispan.org) cache and session drivers for [Laravel for Rust](https://laravel.com/rust).**

[![CI](https://img.shields.io/github/actions/workflow/status/marciopaiva/laravel-rust-infinispan/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/marciopaiva/laravel-rust-infinispan/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/laravel-rust-infinispan?style=flat-square&color=dc2626)](https://crates.io/crates/laravel-rust-infinispan)
[![docs.rs](https://img.shields.io/docsrs/laravel-rust-infinispan?style=flat-square)](https://docs.rs/laravel-rust-infinispan)
[![License](https://img.shields.io/crates/l/laravel-rust-infinispan?style=flat-square&color=dc2626)](#license)

[Quick start](#quick-start) · [Versions](#versions) · [Configuration](#configuration) · [Features](#features) · [Troubleshooting](#troubleshooting)

</div>

- **Cache, locks, rate limiting and sessions** on one shared connection
- **Pure Rust**: speaks the Hot Rod binary protocol through [`hotrod-protocol`](https://crates.io/crates/hotrod-protocol), with no C library or JVM to install
- **Cluster aware**: finds the other nodes and sends each key to the one that owns it
- **Tested on real servers**: every change runs against six Infinispan versions

This is a community package, not affiliated with or endorsed by Laravel.

## Quick start

**1. Install the package** in your Laravel for Rust application

```shell
cargo add laravel-rust-infinispan
```

**2. Register the provider** in `src/app.rs`

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(laravel_rust_infinispan::InfinispanServiceProvider);
    })
```

**3. Start a server** and create the three caches. Skip this step if you already have them.

```shell
docker run -d --name infinispan -p 11222:11222 \
  -e USER=admin -e PASS=secret docker.io/infinispan/server:16.3

# Once the server is up
for cache in laravel-cache laravel-sessions laravel-locks; do
  curl --digest -u admin:secret -H 'Content-Type: application/json' \
    -d '{"local-cache": {}}' "http://127.0.0.1:11222/rest/v2/caches/$cache"
done
```

**4. Select the drivers** in `.env`

```ini
CACHE_STORE=infinispan
SESSION_DRIVER=infinispan

INFINISPAN_SERVERS=127.0.0.1:11222
INFINISPAN_USERNAME=admin
INFINISPAN_PASSWORD=secret
# Only for a server in a local container
INFINISPAN_INTELLIGENCE=basic
```

Laravel's [cache](https://laravel.com/rust/docs/cache) and [session](https://laravel.com/rust/docs/session) APIs now use Infinispan. The client connects on the first cache or session operation, not at boot.

## Versions

| Laravel for Rust | This package |
|---|---|
| 0.5 | 0.5 |
| 0.3 | 0.3, 0.4 |
| 0.2 | 0.1, 0.2 |

Every change is tested against Infinispan 14.0, 15.0, 15.1, 15.2, 16.0 and 16.3.

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `INFINISPAN_SERVERS` | `127.0.0.1:11222` | One or more `host:port`, separated by commas. The client discovers the rest of the cluster. |
| `INFINISPAN_USERNAME` | not set | Without it, the client does not authenticate. |
| `INFINISPAN_PASSWORD` | not set | Required when a username is set. |
| `INFINISPAN_CACHE` | `laravel-cache` | Cache for the cache store. |
| `INFINISPAN_SESSION_CACHE` | `laravel-sessions` | Cache for sessions. |
| `INFINISPAN_LOCK_CACHE` | `laravel-locks` | Cache for atomic locks. |
| `INFINISPAN_INTELLIGENCE` | `hash_distribution_aware` | `basic` only talks to `INFINISPAN_SERVERS`. See [Troubleshooting](#troubleshooting). |

> [!IMPORTANT]
> Use a separate cache for each of the three. `cache:flush` clears the whole cache store, and sharing it would log users out and release locks. On a cluster, create them as `distributed-cache` instead of `local-cache`.

<details>
<summary><b>TLS and authentication mechanisms</b></summary>

| Variable | Default | Meaning |
|---|---|---|
| `INFINISPAN_SASL_MECHANISM` | `SCRAM-SHA-512` | `SCRAM-SHA-512`, `SCRAM-SHA-256`, `DIGEST-SHA-256`, `PLAIN` or `EXTERNAL`. |
| `INFINISPAN_TLS` | `false` | Connect over TLS. |
| `INFINISPAN_TLS_SERVER_NAME` | the first server's host | Name the server certificate must carry. |
| `INFINISPAN_TLS_CA` | the system's trust store | PEM file with the CA certificates to trust. |
| `INFINISPAN_TLS_CERT` | not set | PEM file with the client certificate chain. Set it together with `INFINISPAN_TLS_KEY`. |
| `INFINISPAN_TLS_KEY` | not set | PEM file with the client certificate's private key. |

- Use `PLAIN` only over TLS.
- `EXTERNAL` takes the user from the client certificate. It needs TLS, the certificate and its key, and ignores the username and password.

</details>

<details>
<summary><b>Change settings in code</b></summary>

```rust
use laravel_rust_infinispan::InfinispanConfig;

Application::configure()
    .with_config(|config, _| {
        config.section_mut::<InfinispanConfig>().cache = "my-cache".to_owned();
    })
```

</details>

## Features

| Laravel feature | How it works on Infinispan |
|---|---|
| `get`, `put`, `forget`, `flush`, `many`, `put_many` | Direct Hot Rod operations |
| `add` | Atomic on the server |
| `increment`, `decrement`, `touch` | Versioned writes. Counters retry on conflict and keep their expiry. |
| Rate limiting | Versioned writes |
| Atomic locks | Expire on their own if abandoned. Only the owner can release or refresh one. |
| Sessions | Expire after the session lifetime. A session destroyed during a request stays destroyed. |

Values expire on the server, so there is nothing to prune.

Two details differ from Laravel's `redis` store:

- **TTLs use whole seconds.** A fraction rounds up, so a value never expires early.
- **Counters depend on the clock.** Incrementing works out the time left from the application's clock, so a clock difference with the server moves the expiry by the same amount.

## Troubleshooting

| Symptom | Fix |
|---|---|
| Some operations hang until they time out, with the server in a container (Docker Desktop, rootless Podman, WSL) | Set `INFINISPAN_INTELLIGENCE=basic`. The server announces an address your application cannot reach. |
| Errors that the provider does not implement `ServiceProvider` | The package and `laravel-rust` versions do not match. See [Versions](#versions). |

Ask questions in the [Discussions](https://github.com/marciopaiva/infinispan-hotrod-rs/discussions), and report bugs as [issues](https://github.com/marciopaiva/laravel-rust-infinispan/issues).

## Development

```shell
cargo test

# Tests against a real server
INFINISPAN_VERSION=16.3 ci/infinispan/setup.sh
cargo test --test live_server -- --ignored
ci/infinispan/teardown.sh
```

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
