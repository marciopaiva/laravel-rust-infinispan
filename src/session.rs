//! The `infinispan` session driver.

use std::time::Duration;

use hotrod_protocol::{Expiration, RemoteCache};
use laravel::session::{Identity, SessionStore, Write};

use crate::lifespan;

/// Laravel sessions kept in one Infinispan cache, keyed by session ID.
///
/// It behaves like the built-in `redis` driver: each write gives the
/// session a lifespan of the session lifetime, so Infinispan expires idle
/// sessions on its own and there is no garbage to collect.
#[derive(Clone)]
pub struct InfinispanSessionStore {
    cache: RemoteCache,
}

impl std::fmt::Debug for InfinispanSessionStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InfinispanSessionStore")
            .finish_non_exhaustive()
    }
}

impl InfinispanSessionStore {
    /// A session store over `cache`.
    #[must_use]
    pub const fn new(cache: RemoteCache) -> Self {
        Self { cache }
    }
}

impl SessionStore for InfinispanSessionStore {
    async fn read(&self, id: &str, _lifetime: Duration) -> laravel::Result<Option<String>> {
        let Some(payload) = self.cache.get(id.as_bytes()).await? else {
            return Ok(None);
        };

        String::from_utf8(payload)
            .map(Some)
            .map_err(|_| laravel::Error::msg(format!("the payload of session `{id}` isn't UTF-8")))
    }

    async fn write(
        &self,
        id: &str,
        payload: String,
        lifetime: Duration,
        _identity: &Identity,
        write: Write,
    ) -> laravel::Result<()> {
        let lifespan = lifespan(lifetime);

        // A session that another request destroyed since this one read it,
        // by logging out for example, must stay destroyed: `replace` only
        // writes to a key that still exists.
        match write {
            Write::Existing => {
                self.cache
                    .replace(
                        id.as_bytes(),
                        payload.as_bytes(),
                        lifespan,
                        Expiration::Default,
                    )
                    .await?;
            }
            Write::New => {
                self.cache
                    .put(
                        id.as_bytes(),
                        payload.as_bytes(),
                        lifespan,
                        Expiration::Default,
                    )
                    .await?;
            }
        }

        Ok(())
    }

    async fn destroy(&self, id: &str) -> laravel::Result<()> {
        self.cache.remove(id.as_bytes()).await?;
        Ok(())
    }
}
