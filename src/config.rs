//! Connection settings, read from the environment.

use laravel::config::Env;

/// How the client authenticates. The names match the SASL mechanisms the
/// Infinispan server advertises.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SaslMechanism {
    /// `PLAIN`. Sends the password as is, so use it only over TLS.
    Plain,
    /// `SCRAM-SHA-512`. The server's default, and the default here.
    ScramSha512,
    /// `SCRAM-SHA-256`, for a server that does not offer SCRAM-SHA-512.
    ScramSha256,
    /// `DIGEST-SHA-256`.
    DigestSha256,
    /// `EXTERNAL`. The server takes the user from the client certificate,
    /// so it needs TLS with [`tls_cert`](InfinispanConfig::tls_cert) and
    /// [`tls_key`](InfinispanConfig::tls_key), and no user name.
    External,
}

impl std::str::FromStr for SaslMechanism {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_uppercase().as_str() {
            "PLAIN" => Ok(Self::Plain),
            "SCRAM-SHA-512" => Ok(Self::ScramSha512),
            "SCRAM-SHA-256" => Ok(Self::ScramSha256),
            "DIGEST-SHA-256" => Ok(Self::DigestSha256),
            "EXTERNAL" => Ok(Self::External),
            other => Err(format!(
                "`{other}` is not one of PLAIN, SCRAM-SHA-512, SCRAM-SHA-256, DIGEST-SHA-256 or EXTERNAL"
            )),
        }
    }
}

/// How the client routes requests, from `INFINISPAN_INTELLIGENCE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Intelligence {
    /// `basic`. Every request goes to the configured servers, and the
    /// server forwards it to the node that owns the key. Use it when the
    /// application cannot reach the addresses the servers announce, as
    /// with a server in a container under Docker Desktop, Podman without
    /// root or WSL.
    Basic,
    /// `hash_distribution_aware`, the default. The client learns the
    /// cluster topology and sends each key straight to its owner.
    #[default]
    HashDistributionAware,
}

impl std::str::FromStr for Intelligence {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "basic" => Ok(Self::Basic),
            "hash_distribution_aware" => Ok(Self::HashDistributionAware),
            other => Err(format!(
                "`{other}` is not one of basic or hash_distribution_aware"
            )),
        }
    }
}

/// The settings every Infinispan store in the application shares: one
/// client, so one set of connections, serves both the cache and the
/// session driver.
///
/// The service provider reads it from the environment. An application may
/// change it afterwards in `with_config` with
/// `config.section_mut::<InfinispanConfig>()`.
#[derive(Clone, PartialEq, Eq)]
pub struct InfinispanConfig {
    /// Seed servers as `host:port`, from `INFINISPAN_SERVERS`, separated by
    /// commas. The client learns the rest of a cluster from them.
    pub servers: Vec<String>,
    /// From `INFINISPAN_USERNAME`. Without it the client does not
    /// authenticate.
    pub username: Option<String>,
    /// From `INFINISPAN_PASSWORD`.
    pub password: Option<String>,
    /// From `INFINISPAN_SASL_MECHANISM`.
    pub sasl_mechanism: SaslMechanism,
    /// The cache the `infinispan` cache store uses, from `INFINISPAN_CACHE`.
    /// Flushing the Laravel cache clears this whole cache, so give it a cache
    /// of its own.
    pub cache: String,
    /// The cache the `infinispan` session driver uses, from
    /// `INFINISPAN_SESSION_CACHE`. Keep it apart from [`cache`](Self::cache)
    /// so a cache flush does not log every user out.
    pub session_cache: String,
    /// The cache the `infinispan` cache store keeps atomic locks in, from
    /// `INFINISPAN_LOCK_CACHE`. Laravel keeps locks held across a cache
    /// flush, so they need a cache apart from [`cache`](Self::cache).
    pub lock_cache: String,
    /// Whether to connect over TLS, from `INFINISPAN_TLS`.
    pub tls: bool,
    /// The name the seed server's certificate must carry, from
    /// `INFINISPAN_TLS_SERVER_NAME`. Defaults to the first seed's host.
    pub tls_server_name: Option<String>,
    /// A PEM file with the CA certificates to trust, from
    /// `INFINISPAN_TLS_CA`. Without it the operating system's trust store is
    /// used.
    pub tls_ca: Option<String>,
    /// A PEM file with the client certificate chain, from
    /// `INFINISPAN_TLS_CERT`, for a server that asks for one. `EXTERNAL`
    /// authentication takes the user from it.
    pub tls_cert: Option<String>,
    /// A PEM file with the private key of [`tls_cert`](Self::tls_cert),
    /// from `INFINISPAN_TLS_KEY`.
    pub tls_key: Option<String>,
    /// How the client routes requests, from `INFINISPAN_INTELLIGENCE`.
    pub intelligence: Intelligence,
}

/// Prints every setting except the password, which shows only whether one
/// is set: a configuration printed into a log must not leak it.
impl std::fmt::Debug for InfinispanConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InfinispanConfig")
            .field("servers", &self.servers)
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("sasl_mechanism", &self.sasl_mechanism)
            .field("cache", &self.cache)
            .field("session_cache", &self.session_cache)
            .field("lock_cache", &self.lock_cache)
            .field("tls", &self.tls)
            .field("tls_server_name", &self.tls_server_name)
            .field("tls_ca", &self.tls_ca)
            .field("tls_cert", &self.tls_cert)
            .field("tls_key", &self.tls_key)
            .field("intelligence", &self.intelligence)
            .finish()
    }
}

impl Default for InfinispanConfig {
    fn default() -> Self {
        Self {
            servers: vec!["127.0.0.1:11222".to_owned()],
            username: None,
            password: None,
            sasl_mechanism: SaslMechanism::ScramSha512,
            cache: "laravel-cache".to_owned(),
            session_cache: "laravel-sessions".to_owned(),
            lock_cache: "laravel-locks".to_owned(),
            tls: false,
            tls_server_name: None,
            tls_ca: None,
            tls_cert: None,
            tls_key: None,
            intelligence: Intelligence::default(),
        }
    }
}

impl InfinispanConfig {
    /// Reads the settings from the environment, falling back to
    /// [`Default`] for every variable that is not set.
    #[must_use]
    pub fn from_env(env: &Env) -> Self {
        let defaults = Self::default();

        Self {
            servers: env
                .get::<String>("INFINISPAN_SERVERS")
                .map_or(defaults.servers, |servers| parse_servers(&servers)),
            username: env.get("INFINISPAN_USERNAME"),
            password: env.get("INFINISPAN_PASSWORD"),
            sasl_mechanism: env
                .get("INFINISPAN_SASL_MECHANISM")
                .unwrap_or(defaults.sasl_mechanism),
            cache: env.get("INFINISPAN_CACHE").unwrap_or(defaults.cache),
            session_cache: env
                .get("INFINISPAN_SESSION_CACHE")
                .unwrap_or(defaults.session_cache),
            lock_cache: env
                .get("INFINISPAN_LOCK_CACHE")
                .unwrap_or(defaults.lock_cache),
            tls: env.get("INFINISPAN_TLS").unwrap_or(defaults.tls),
            tls_server_name: env.get("INFINISPAN_TLS_SERVER_NAME"),
            tls_ca: env.get("INFINISPAN_TLS_CA"),
            tls_cert: env.get("INFINISPAN_TLS_CERT"),
            tls_key: env.get("INFINISPAN_TLS_KEY"),
            intelligence: env
                .get("INFINISPAN_INTELLIGENCE")
                .unwrap_or(defaults.intelligence),
        }
    }
}

fn parse_servers(servers: &str) -> Vec<String> {
    servers
        .split(',')
        .map(str::trim)
        .filter(|server| !server.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_split_on_commas_and_trimmed() {
        assert_eq!(
            parse_servers(" a:11222, b:11322 ,,"),
            vec!["a:11222".to_owned(), "b:11322".to_owned()]
        );
    }

    #[test]
    fn debug_never_prints_the_password() {
        let config = InfinispanConfig {
            username: Some("app".to_owned()),
            password: Some("s3cr3t-value".to_owned()),
            ..InfinispanConfig::default()
        };

        let printed = format!("{config:?}");
        assert!(printed.contains("app"));
        assert!(printed.contains("<redacted>"));
        assert!(!printed.contains("s3cr3t-value"), "{printed}");
    }

    #[test]
    fn intelligence_names_ignore_case() {
        assert_eq!("BASIC".parse::<Intelligence>(), Ok(Intelligence::Basic));
        assert_eq!(
            "hash_distribution_aware".parse::<Intelligence>(),
            Ok(Intelligence::HashDistributionAware)
        );
        assert!("topology_aware".parse::<Intelligence>().is_err());
    }

    #[test]
    fn sasl_mechanism_names_ignore_case() {
        assert_eq!("plain".parse(), Ok(SaslMechanism::Plain));
        assert_eq!("Scram-Sha-512".parse(), Ok(SaslMechanism::ScramSha512));
        assert_eq!("DIGEST-SHA-256".parse(), Ok(SaslMechanism::DigestSha256));
        assert_eq!("scram-sha-256".parse(), Ok(SaslMechanism::ScramSha256));
        assert_eq!("External".parse(), Ok(SaslMechanism::External));
        assert!("GSSAPI".parse::<SaslMechanism>().is_err());
    }
}
