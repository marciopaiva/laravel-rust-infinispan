#![allow(dead_code)]

use laravel::foundation::ApplicationBuilder;
use laravel::testing::prelude::*;
use laravel_rust_infinispan::InfinispanServiceProvider;

/// A test application with the provider registered and no other setup.
pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(InfinispanServiceProvider);
        })
}

/// A test application that uses Infinispan for both cache and sessions,
/// against the server the live-server fixture starts (see `ci/`).
pub fn configure_live() -> ApplicationBuilder {
    configure().with_envs([
        ("CACHE_STORE", "infinispan".to_owned()),
        ("SESSION_DRIVER", "infinispan".to_owned()),
        (
            "INFINISPAN_SERVERS",
            var("INFINISPAN_SERVERS", "127.0.0.1:11222"),
        ),
        (
            "INFINISPAN_USERNAME",
            var("INFINISPAN_USERNAME", "testuser"),
        ),
        (
            "INFINISPAN_PASSWORD",
            var("INFINISPAN_PASSWORD", "testpass"),
        ),
    ])
}

pub fn create() -> Application {
    configure().create()
}

pub fn create_live() -> Application {
    configure_live().create()
}

fn var(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}
