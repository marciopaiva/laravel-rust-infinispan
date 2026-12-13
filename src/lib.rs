//! [Infinispan](https://infinispan.org) cache and session drivers for
//! [Laravel for Rust](https://laravel.com/rust), over the Hot Rod binary
//! protocol.
//!
//! Register [`InfinispanServiceProvider`] in `src/app.rs`:
//!
//! ```ignore
//! use laravel::Application;
//!
//! Application::configure()
//!     .with_providers(|providers| {
//!         providers.add(laravel_rust_infinispan::InfinispanServiceProvider);
//!     })
//! ```
//!
//! Then select the drivers in `.env`:
//!
//! ```ini
//! CACHE_STORE=infinispan
//! SESSION_DRIVER=infinispan
//! INFINISPAN_SERVERS=127.0.0.1:11222
//! INFINISPAN_USERNAME=admin
//! INFINISPAN_PASSWORD=secret
//! ```
//!
//! The provider adds a cache store named `infinispan`, registers the
//! `infinispan` cache and session drivers, and binds one shared
//! [`Infinispan`] client. The client connects on the first cache or session
//! operation, not at boot. [`InfinispanConfig`] lists every variable it
//! reads.

#![forbid(unsafe_code)]

mod cache;
mod client;
mod config;
mod session;

use std::time::Duration;

use hotrod_protocol::Expiration;
use laravel::config::cache::StoreConfig;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

pub use crate::cache::InfinispanStore;
pub use crate::client::Infinispan;
pub use crate::config::{InfinispanConfig, Intelligence, SaslMechanism};
pub use crate::session::InfinispanSessionStore;

/// The name of the driver, and of the cache store the provider adds.
pub const DRIVER: &str = "infinispan";

/// Wires Infinispan into a Laravel application: the configuration, the
/// shared client, and the cache and session drivers.
///
/// Every piece is lazy, so an application that installs the provider but
/// selects other drivers never opens a connection.
#[derive(Debug, Clone, Copy, Default)]
pub struct InfinispanServiceProvider;

impl ServiceProvider for InfinispanServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.set(InfinispanConfig::from_env(env));
        config.cache.add_store(DRIVER, StoreConfig::custom(DRIVER));
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(async |app| {
            let config = app.config().section::<InfinispanConfig>().clone();
            Infinispan::connect(config).await
        });

        app.cache().extend(DRIVER, async |app, _definition| {
            let infinispan = app.resolve::<Infinispan>().await?;
            Ok(InfinispanStore::new(infinispan.cache()).with_lock_cache(infinispan.lock_cache()))
        });

        app.sessions().extend(DRIVER, async |app| {
            let infinispan = app.resolve::<Infinispan>().await?;
            Ok(InfinispanSessionStore::new(infinispan.session_cache()))
        });
    }
}

/// A Laravel duration as a Hot Rod lifespan. Hot Rod counts whole seconds
/// here, so a fraction rounds up: a value never expires before its time.
pub(crate) fn lifespan(duration: Duration) -> Expiration {
    let seconds = duration.as_secs() + u64::from(duration.subsec_nanos() > 0);
    Expiration::Seconds(seconds.max(1))
}
