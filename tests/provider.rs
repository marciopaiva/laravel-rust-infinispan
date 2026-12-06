//! Checks the provider's wiring without a server: nothing here connects.

mod common;

use laravel::testing::prelude::*;
use laravel_rust_infinispan::{DRIVER, InfinispanConfig, SaslMechanism};

fn create() -> Application {
    common::configure()
        .with_envs([
            ("INFINISPAN_SERVERS", "a.example:11222, b.example:11322"),
            ("INFINISPAN_USERNAME", "app"),
            ("INFINISPAN_PASSWORD", "secret"),
            ("INFINISPAN_SASL_MECHANISM", "digest-sha-256"),
            ("INFINISPAN_CACHE", "app-cache"),
            ("INFINISPAN_TLS", "true"),
        ])
        .create()
}

#[laravel::test(app = create)]
async fn the_provider_reads_its_settings_from_the_environment(app: Application) {
    let config = app.config().section::<InfinispanConfig>();

    assert_eq!(config.servers, ["a.example:11222", "b.example:11322"]);
    assert_eq!(config.username.as_deref(), Some("app"));
    assert_eq!(config.password.as_deref(), Some("secret"));
    assert_eq!(config.sasl_mechanism, SaslMechanism::DigestSha256);
    assert_eq!(config.cache, "app-cache");
    assert_eq!(config.session_cache, "laravel-sessions");
    assert_eq!(config.lock_cache, "laravel-locks");
    assert!(config.tls);
}

#[laravel::test(app = common::create)]
async fn the_provider_adds_an_infinispan_cache_store(app: Application) {
    assert!(app.config().cache.stores.contains_key(DRIVER));
}
