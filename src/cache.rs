//! The `infinispan` cache store.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use hotrod_protocol::{Expiration, RemoteCache, VersionedResult, VersionedValue};
use laravel::cache::Store;

use crate::lifespan;

/// How many times a read-modify-write operation tries before it gives up,
/// when other writers keep changing the key between its read and its
/// write. With [`backoff`] between attempts this rides out heavy contention
/// on one key; giving up still beats retrying forever.
const MAX_ATTEMPTS: u32 = 32;

/// A Laravel cache store kept in one Infinispan cache.
///
/// Every value is written with a lifespan, so Infinispan expires it on its
/// own and [`prune`](Store::prune) has nothing to do. Atomic operations
/// (`add`, `increment`, `compare_and_swap`, `touch`) use Hot Rod's
/// conditional and versioned writes.
///
/// Atomic locks need a second cache, given with
/// [`with_lock_cache`](Self::with_lock_cache): Laravel keeps locks held
/// across a [`flush`](Store::flush), which clears the value cache. A lock
/// is an entry whose value is its owner and whose lifespan is the lock's
/// duration, so an abandoned lock expires on its own.
#[derive(Debug, Clone)]
pub struct InfinispanStore {
    cache: RemoteCache,
    locks: Option<RemoteCache>,
}

impl InfinispanStore {
    /// A store over `cache`. [`flush`](Store::flush) clears that whole
    /// cache, so it should hold nothing but this store's values.
    #[must_use]
    pub const fn new(cache: RemoteCache) -> Self {
        Self { cache, locks: None }
    }

    /// Keeps atomic locks in `locks`, which must be a different cache from
    /// the one given to [`new`](Self::new). Without it, the lock methods
    /// fail, and so does Laravel's `cache::lock`.
    #[must_use]
    pub fn with_lock_cache(mut self, locks: RemoteCache) -> Self {
        self.locks = Some(locks);
        self
    }

    fn locks(&self) -> laravel::Result<&RemoteCache> {
        self.locks.as_ref().ok_or_else(|| {
            laravel::Error::msg(
                "this Infinispan cache store has no lock cache, so it can't take locks",
            )
        })
    }
}

impl Store for InfinispanStore {
    async fn get(&self, key: &str) -> laravel::Result<Option<String>> {
        self.cache
            .get(key.as_bytes())
            .await?
            .map(|value| text(key, value))
            .transpose()
    }

    async fn put(&self, key: &str, value: String, ttl: Duration) -> laravel::Result<()> {
        self.cache
            .put(
                key.as_bytes(),
                value.as_bytes(),
                lifespan(ttl),
                Expiration::Default,
            )
            .await?;
        Ok(())
    }

    async fn add(&self, key: &str, value: String, ttl: Duration) -> laravel::Result<bool> {
        Ok(self
            .cache
            .put_if_absent(
                key.as_bytes(),
                value.as_bytes(),
                lifespan(ttl),
                Expiration::Default,
            )
            .await?)
    }

    async fn increment(&self, key: &str, by: i64) -> laravel::Result<Option<i64>> {
        for attempt in 0..MAX_ATTEMPTS {
            let Some(entry) = self.cache.get_with_version(key.as_bytes()).await? else {
                return Ok(None);
            };
            let current = integer(key, &entry.value)?;
            let next = current.checked_add(by).ok_or_else(|| {
                laravel::Error::msg(format!(
                    "incrementing the cached value of `{key}` by {by} overflows"
                ))
            })?;

            match self
                .cache
                .replace_if_unmodified(
                    key.as_bytes(),
                    next.to_string().as_bytes(),
                    entry.version,
                    remaining_lifespan(&entry, SystemTime::now()),
                    Expiration::Default,
                )
                .await?
            {
                VersionedResult::Success => return Ok(Some(next)),
                VersionedResult::NotFound => return Ok(None),
                VersionedResult::Stale => backoff(attempt).await,
            }
        }

        Err(kept_changing(key))
    }

    async fn forget(&self, key: &str) -> laravel::Result<bool> {
        Ok(self.cache.remove(key.as_bytes()).await?)
    }

    async fn flush(&self) -> laravel::Result<()> {
        self.cache.clear().await?;
        Ok(())
    }

    async fn compare_and_swap(
        &self,
        key: &str,
        current: Option<&str>,
        new: String,
        ttl: Duration,
    ) -> laravel::Result<bool> {
        let Some(current) = current else {
            return self.add(key, new, ttl).await;
        };

        let Some(entry) = self.cache.get_with_version(key.as_bytes()).await? else {
            return Ok(false);
        };
        if entry.value != current.as_bytes() {
            return Ok(false);
        }

        let result = self
            .cache
            .replace_if_unmodified(
                key.as_bytes(),
                new.as_bytes(),
                entry.version,
                lifespan(ttl),
                Expiration::Default,
            )
            .await?;
        Ok(result == VersionedResult::Success)
    }

    async fn touch(&self, key: &str, ttl: Duration) -> laravel::Result<bool> {
        for attempt in 0..MAX_ATTEMPTS {
            let Some(entry) = self.cache.get_with_version(key.as_bytes()).await? else {
                return Ok(false);
            };

            match self
                .cache
                .replace_if_unmodified(
                    key.as_bytes(),
                    &entry.value,
                    entry.version,
                    lifespan(ttl),
                    Expiration::Default,
                )
                .await?
            {
                VersionedResult::Success => return Ok(true),
                VersionedResult::NotFound => return Ok(false),
                VersionedResult::Stale => backoff(attempt).await,
            }
        }

        Err(kept_changing(key))
    }

    async fn many(&self, keys: &[String]) -> laravel::Result<Vec<Option<String>>> {
        let mut found = self
            .cache
            .get_all(keys.iter().map(String::as_bytes))
            .await?;

        keys.iter()
            .map(|key| {
                found
                    .remove(key.as_bytes())
                    .map(|value| text(key, value))
                    .transpose()
            })
            .collect()
    }

    async fn put_many(&self, values: Vec<(String, String)>, ttl: Duration) -> laravel::Result<()> {
        // Infinispan may keep any of the values sent for a repeated key.
        // Laravel's own stores keep the last one, so send only that.
        let values: HashMap<String, String> = values.into_iter().collect();

        self.cache
            .put_all(values, lifespan(ttl), Expiration::Default)
            .await?;
        Ok(())
    }

    async fn acquire_lock(&self, name: &str, owner: &str, ttl: Duration) -> laravel::Result<bool> {
        Ok(self
            .locks()?
            .put_if_absent(
                name.as_bytes(),
                owner.as_bytes(),
                lifespan(ttl),
                Expiration::Default,
            )
            .await?)
    }

    async fn release_lock(&self, name: &str, owner: &str) -> laravel::Result<bool> {
        let locks = self.locks()?;
        let Some(lock) = locks.get_with_version(name.as_bytes()).await? else {
            return Ok(false);
        };
        if lock.value != owner.as_bytes() {
            return Ok(false);
        }

        // The version makes the check and the removal one atomic step: if
        // the lock expired and another owner took it in between, the
        // version no longer matches and that owner's lock stays.
        let result = locks
            .remove_if_unmodified(name.as_bytes(), lock.version)
            .await?;
        Ok(result == VersionedResult::Success)
    }

    async fn force_release_lock(&self, name: &str) -> laravel::Result<()> {
        self.locks()?.remove(name.as_bytes()).await?;
        Ok(())
    }

    async fn refresh_lock(&self, name: &str, owner: &str, ttl: Duration) -> laravel::Result<bool> {
        let locks = self.locks()?;
        let Some(lock) = locks.get_with_version(name.as_bytes()).await? else {
            return Ok(false);
        };
        if lock.value != owner.as_bytes() {
            return Ok(false);
        }

        let result = locks
            .replace_if_unmodified(
                name.as_bytes(),
                owner.as_bytes(),
                lock.version,
                lifespan(ttl),
                Expiration::Default,
            )
            .await?;
        Ok(result == VersionedResult::Success)
    }

    async fn lock_owner(&self, name: &str) -> laravel::Result<Option<String>> {
        self.locks()?
            .get(name.as_bytes())
            .await?
            .map(|owner| text(name, owner))
            .transpose()
    }
}

/// The lifespan that keeps an entry's current expiry when it is written
/// again, since a Hot Rod write always sets a new one.
///
/// It is measured from the creation time the server reports, against this
/// machine's clock, so clock skew between the two moves the expiry by the
/// same amount. An entry with no creation time keeps its full lifespan.
fn remaining_lifespan(entry: &VersionedValue, now: SystemTime) -> Expiration {
    let (Expiration::Seconds(seconds), Some(created)) = (entry.lifespan, entry.created) else {
        return entry.lifespan;
    };

    let expires = created + Duration::from_secs(seconds);
    let remaining = expires.duration_since(now).unwrap_or(Duration::ZERO);
    lifespan(remaining)
}

/// Waits a random time before a retry, up to a ceiling that doubles with
/// each attempt from 1ms to 64ms. Retrying at once makes writers that just
/// collided collide again; the random spread lets one of them win each
/// round instead.
async fn backoff(attempt: u32) {
    use std::hash::{BuildHasher, Hasher};

    let ceiling_micros = 1_000u64 << attempt.min(6);
    // A fresh RandomState is randomly seeded, which is enough jitter here
    // without another dependency.
    let random = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    tokio::time::sleep(Duration::from_micros(random % ceiling_micros)).await;
}

fn text(key: &str, value: Vec<u8>) -> laravel::Result<String> {
    String::from_utf8(value).map_err(|_| {
        laravel::Error::msg(format!(
            "the cached value of `{key}` isn't UTF-8, so another client wrote it"
        ))
    })
}

fn integer(key: &str, value: &[u8]) -> laravel::Result<i64> {
    std::str::from_utf8(value)
        .ok()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| {
            laravel::Error::msg(format!(
                "the cached value of `{key}` isn't an integer, so it can't be incremented"
            ))
        })
}

fn kept_changing(key: &str) -> laravel::Error {
    laravel::Error::msg(format!(
        "the cached value of `{key}` kept changing while it was updated"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(lifespan: Expiration, created: Option<SystemTime>) -> VersionedValue {
        VersionedValue {
            value: b"1".to_vec(),
            version: 1,
            created,
            lifespan,
            last_used: None,
            max_idle: Expiration::Default,
        }
    }

    #[test]
    fn lifespan_rounds_fractions_up() {
        assert_eq!(lifespan(Duration::from_secs(60)), Expiration::Seconds(60));
        assert_eq!(
            lifespan(Duration::from_millis(60_001)),
            Expiration::Seconds(61)
        );
        assert_eq!(lifespan(Duration::from_millis(1)), Expiration::Seconds(1));
    }

    #[test]
    fn remaining_lifespan_keeps_the_original_expiry() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let now = created + Duration::from_secs(25);
        let entry = entry(Expiration::Seconds(60), Some(created));

        assert_eq!(remaining_lifespan(&entry, now), Expiration::Seconds(35));
    }

    #[test]
    fn remaining_lifespan_never_reaches_zero() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let now = created + Duration::from_secs(90);
        let entry = entry(Expiration::Seconds(60), Some(created));

        assert_eq!(remaining_lifespan(&entry, now), Expiration::Seconds(1));
    }

    #[test]
    fn remaining_lifespan_without_a_creation_time_keeps_the_lifespan() {
        let entry = entry(Expiration::Seconds(60), None);

        assert_eq!(
            remaining_lifespan(&entry, SystemTime::now()),
            Expiration::Seconds(60)
        );
    }

    #[test]
    fn integer_rejects_text() {
        assert_eq!(integer("k", b"-42").ok(), Some(-42));
        assert!(integer("k", b"forty-two").is_err());
    }
}
