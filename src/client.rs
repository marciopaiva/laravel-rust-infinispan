//! The shared client, built once from [`InfinispanConfig`].

use hotrod_protocol::{ClientIntelligence, HotRodClient, RemoteCache, TlsConfig};

use crate::config::{InfinispanConfig, Intelligence, SaslMechanism};

/// One Hot Rod client for the whole application, registered as a
/// singleton by [`InfinispanServiceProvider`](crate::InfinispanServiceProvider).
///
/// The cache store and the session driver both take their caches from it,
/// so they share one connection pool and one view of the cluster topology.
/// An application can also inject it to reach Infinispan directly.
// Debug is safe to derive: InfinispanConfig's own impl redacts the
// password, and HotRodClient's prints no credentials.
#[derive(Debug)]
pub struct Infinispan {
    client: HotRodClient,
    config: InfinispanConfig,
}

impl Infinispan {
    /// Resolves the seed servers, connects, and authenticates when a
    /// username is configured.
    ///
    /// # Errors
    ///
    /// Fails when no seed resolves or answers, when the TLS settings or the
    /// CA file are invalid, or when authentication is refused.
    pub async fn connect(config: InfinispanConfig) -> laravel::Result<Self> {
        if config.servers.is_empty() {
            return Err(laravel::Error::msg(
                "no Infinispan server is configured: set INFINISPAN_SERVERS",
            ));
        }

        // The builder resolves the host names and authenticates before it
        // returns, so the client is never handed out unauthenticated.
        let mut builder = HotRodClient::builder()
            .servers(config.servers.iter().cloned())
            .client_intelligence(match config.intelligence {
                Intelligence::Basic => ClientIntelligence::Basic,
                Intelligence::HashDistributionAware => ClientIntelligence::HashDistributionAware,
            });
        if config.tls {
            builder = builder.tls(tls_config(&config).await?);
        }
        if let Some(username) = &config.username {
            let password = config.password.clone().ok_or_else(|| {
                laravel::Error::msg("INFINISPAN_USERNAME is set, but INFINISPAN_PASSWORD is not")
            })?;
            let username = username.clone();
            builder = match config.sasl_mechanism {
                SaslMechanism::Plain => builder.plain(username, password),
                SaslMechanism::ScramSha512 => builder.scram(username, password),
                SaslMechanism::DigestSha256 => builder.digest(username, password),
            };
        }

        let client = builder.connect().await?;
        Ok(Self { client, config })
    }

    /// The underlying client, for operations the Laravel drivers do not
    /// cover.
    #[must_use]
    pub const fn client(&self) -> &HotRodClient {
        &self.client
    }

    /// The settings this client was built from.
    #[must_use]
    pub const fn config(&self) -> &InfinispanConfig {
        &self.config
    }

    /// The cache the `infinispan` cache store uses.
    #[must_use]
    pub fn cache(&self) -> RemoteCache {
        self.client.cache(self.config.cache.clone())
    }

    /// The cache the `infinispan` cache store keeps atomic locks in.
    #[must_use]
    pub fn lock_cache(&self) -> RemoteCache {
        self.client.cache(self.config.lock_cache.clone())
    }

    /// The cache the `infinispan` session driver uses.
    #[must_use]
    pub fn session_cache(&self) -> RemoteCache {
        self.client.cache(self.config.session_cache.clone())
    }
}

async fn tls_config(config: &InfinispanConfig) -> laravel::Result<TlsConfig> {
    let server_name = match &config.tls_server_name {
        Some(name) => name.clone(),
        None => config
            .servers
            .first()
            .map_or_else(String::new, |server| host(server).to_owned()),
    };

    let ca_certificate = match &config.tls_ca {
        Some(path) => Some(tokio::fs::read(path).await.map_err(|error| {
            laravel::Error::msg(format!(
                "the Infinispan CA file `{path}` can't be read: {error}"
            ))
        })?),
        None => None,
    };

    Ok(TlsConfig {
        server_name,
        ca_certificate,
        client_identity: None,
    })
}

/// The host part of `host:port`, without the brackets of an IPv6 literal.
fn host(server: &str) -> &str {
    let host = server.rsplit_once(':').map_or(server, |(host, _)| host);
    host.trim_start_matches('[').trim_end_matches(']')
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn host_drops_the_port() {
        assert_eq!(host("cache.example.com:11222"), "cache.example.com");
        assert_eq!(host("[::1]:11222"), "::1");
        assert_eq!(host("cache.example.com"), "cache.example.com");
    }
}
