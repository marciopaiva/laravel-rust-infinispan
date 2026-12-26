//! Tests against a real Infinispan server. They are ignored by default; CI
//! runs them against the server `ci/infinispan/setup.sh` starts:
//!
//! ```sh
//! ci/infinispan/setup.sh
//! cargo test --test live_server -- --ignored
//! ci/infinispan/teardown.sh
//! ```

mod common;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hotrod_protocol::Expiration;
use laravel::cache::Store;
use laravel::session::{Identity, Session, SessionStore, Write};
use laravel::testing::prelude::*;
use laravel_rust_infinispan::{
    Infinispan, InfinispanConfig, InfinispanSessionStore, InfinispanStore, Intelligence,
    SaslMechanism,
};

const MINUTE: Duration = Duration::from_secs(60);

async fn infinispan() -> Infinispan {
    let var =
        |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let config = InfinispanConfig {
        servers: vec![var("INFINISPAN_SERVERS", "127.0.0.1:11222")],
        username: Some(var("INFINISPAN_USERNAME", "testuser")),
        password: Some(var("INFINISPAN_PASSWORD", "testpass")),
        ..InfinispanConfig::default()
    };
    Infinispan::connect(config)
        .await
        .expect("connect to the live server")
}

/// The same as [`infinispan`], with `SCRAM-SHA-256` in place of the
/// default `SCRAM-SHA-512`.
#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn scram_sha_256_authenticates() {
    let var =
        |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let config = InfinispanConfig {
        servers: vec![var("INFINISPAN_SERVERS", "127.0.0.1:11222")],
        username: Some(var("INFINISPAN_USERNAME", "testuser")),
        password: Some(var("INFINISPAN_PASSWORD", "testpass")),
        sasl_mechanism: SaslMechanism::ScramSha256,
        ..InfinispanConfig::default()
    };
    let infinispan = Infinispan::connect(config)
        .await
        .expect("connect with SCRAM-SHA-256");
    infinispan.cache().ping().await.expect("ping");
}

/// A key no other test, or earlier run, uses.
fn key(name: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{name}-{nanos}-{}", COUNTER.fetch_add(1, Ordering::Relaxed))
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn put_get_and_forget() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("put");

    assert_eq!(store.get(&key).await.unwrap(), None);
    store
        .put(&key, "\"value\"".to_owned(), MINUTE)
        .await
        .unwrap();
    assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("\"value\""));
    assert!(store.forget(&key).await.unwrap());
    assert!(!store.forget(&key).await.unwrap());
    assert_eq!(store.get(&key).await.unwrap(), None);
}

/// With `basic` intelligence the client keeps to the configured server,
/// which is what an application needs when the server runs in a container
/// whose announced address it cannot reach.
#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn basic_intelligence_keeps_to_the_configured_server() {
    let var =
        |name: &str, default: &str| std::env::var(name).unwrap_or_else(|_| default.to_owned());
    let infinispan = Infinispan::connect(InfinispanConfig {
        servers: vec![var("INFINISPAN_SERVERS", "127.0.0.1:11222")],
        username: Some(var("INFINISPAN_USERNAME", "testuser")),
        password: Some(var("INFINISPAN_PASSWORD", "testpass")),
        intelligence: Intelligence::Basic,
        ..InfinispanConfig::default()
    })
    .await
    .expect("connect to the live server");
    let store = InfinispanStore::new(infinispan.cache());
    let key = key("basic");

    store
        .put(&key, "\"value\"".to_owned(), MINUTE)
        .await
        .unwrap();
    assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("\"value\""));
    assert!(store.forget(&key).await.unwrap());

    // One server, so this checks that the option is accepted and works;
    // hotrod-protocol's cluster tests check that the client keeps to its
    // seed.
    assert_eq!(infinispan.client().pool_statistics().len(), 1);
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn add_stores_only_a_missing_key() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("add");

    assert!(store.add(&key, "1".to_owned(), MINUTE).await.unwrap());
    assert!(!store.add(&key, "2".to_owned(), MINUTE).await.unwrap());
    assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("1"));
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn values_expire_after_their_ttl() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("expire");

    store
        .put(&key, "1".to_owned(), Duration::from_secs(1))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(store.get(&key).await.unwrap(), None);
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn increment_keeps_the_expiry_and_misses_a_missing_key() {
    let infinispan = infinispan().await;
    let store = InfinispanStore::new(infinispan.cache());
    let key = key("increment");

    assert_eq!(store.increment(&key, 1).await.unwrap(), None);
    assert_eq!(store.get(&key).await.unwrap(), None);

    store
        .put(&key, "5".to_owned(), Duration::from_secs(30))
        .await
        .unwrap();
    assert_eq!(store.increment(&key, 2).await.unwrap(), Some(7));
    assert_eq!(store.increment(&key, -10).await.unwrap(), Some(-3));

    let entry = infinispan
        .cache()
        .get_with_version(key.as_bytes())
        .await
        .unwrap()
        .unwrap();
    match entry.lifespan {
        Expiration::Seconds(seconds) => assert!(seconds <= 30, "lifespan grew to {seconds}s"),
        other => panic!("the entry lost its lifespan: {other:?}"),
    }
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn increment_rejects_a_value_that_is_not_an_integer() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("not-integer");

    store
        .put(&key, "\"text\"".to_owned(), MINUTE)
        .await
        .unwrap();
    assert!(store.increment(&key, 1).await.is_err());

    store.put(&key, i64::MAX.to_string(), MINUTE).await.unwrap();
    assert!(store.increment(&key, 1).await.is_err());
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn concurrent_increments_are_not_lost() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("concurrent");
    store.put(&key, "0".to_owned(), MINUTE).await.unwrap();

    // More writers than CPU cores, all on one key, so most attempts
    // collide: this is the contention the retry backoff exists for.
    let tasks: Vec<_> = (0..16)
        .map(|_| {
            let (store, key) = (store.clone(), key.clone());
            tokio::spawn(async move {
                for _ in 0..5 {
                    store.increment(&key, 1).await.unwrap();
                }
            })
        })
        .collect();
    for task in tasks {
        task.await.unwrap();
    }

    assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("80"));
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn compare_and_swap_writes_only_over_the_expected_value() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("cas");

    assert!(
        store
            .compare_and_swap(&key, None, "1".to_owned(), MINUTE)
            .await
            .unwrap()
    );
    assert!(
        !store
            .compare_and_swap(&key, None, "2".to_owned(), MINUTE)
            .await
            .unwrap()
    );
    assert!(
        !store
            .compare_and_swap(&key, Some("9"), "2".to_owned(), MINUTE)
            .await
            .unwrap()
    );
    assert!(
        store
            .compare_and_swap(&key, Some("1"), "2".to_owned(), MINUTE)
            .await
            .unwrap()
    );
    assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("2"));
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn touch_extends_an_existing_value() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let key = key("touch");

    assert!(!store.touch(&key, MINUTE).await.unwrap());

    store
        .put(&key, "1".to_owned(), Duration::from_secs(1))
        .await
        .unwrap();
    assert!(store.touch(&key, MINUTE).await.unwrap());
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("1"));
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn many_and_put_many_keep_the_order_of_keys() {
    let store = InfinispanStore::new(infinispan().await.cache());
    let (a, b, missing) = (key("many-a"), key("many-b"), key("many-missing"));

    store
        .put_many(
            vec![(a.clone(), "1".to_owned()), (b.clone(), "2".to_owned())],
            MINUTE,
        )
        .await
        .unwrap();

    let values = store.many(&[b, missing, a]).await.unwrap();
    assert_eq!(values, [Some("2".to_owned()), None, Some("1".to_owned())]);
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn put_many_keeps_the_last_value_of_a_repeated_key() {
    let store = InfinispanStore::new(infinispan().await.cache());

    // Without the driver's help the server keeps a random one, so one try
    // could pass by luck.
    for _ in 0..30 {
        let key = key("many-repeated");
        let values = ["1", "2", "3"].map(|value| (key.clone(), value.to_owned()));
        store.put_many(values.to_vec(), MINUTE).await.unwrap();

        assert_eq!(store.get(&key).await.unwrap().as_deref(), Some("3"));
    }
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn flush_clears_the_whole_cache() {
    // A cache of its own, so flushing it cannot disturb the other tests.
    let infinispan = infinispan().await;
    let store = InfinispanStore::new(infinispan.client().cache("laravel-flush-test"));
    let key = key("flush");

    store.put(&key, "1".to_owned(), MINUTE).await.unwrap();
    store.flush().await.unwrap();
    assert_eq!(store.get(&key).await.unwrap(), None);
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn locks_stay_held_across_a_flush() {
    let infinispan = infinispan().await;
    let store = InfinispanStore::new(infinispan.client().cache("laravel-flush-test"))
        .with_lock_cache(infinispan.lock_cache());
    let name = key("flush-lock");

    assert!(store.acquire_lock(&name, "owner", MINUTE).await.unwrap());
    store.flush().await.unwrap();
    assert_eq!(
        store.lock_owner(&name).await.unwrap().as_deref(),
        Some("owner")
    );
}

fn store_with_locks(infinispan: &Infinispan) -> InfinispanStore {
    InfinispanStore::new(infinispan.cache()).with_lock_cache(infinispan.lock_cache())
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn a_lock_has_one_owner_until_it_is_released() {
    let store = store_with_locks(&infinispan().await);
    let name = key("lock");

    assert_eq!(store.lock_owner(&name).await.unwrap(), None);
    assert!(store.acquire_lock(&name, "first", MINUTE).await.unwrap());
    assert!(!store.acquire_lock(&name, "second", MINUTE).await.unwrap());
    assert_eq!(
        store.lock_owner(&name).await.unwrap().as_deref(),
        Some("first")
    );

    assert!(!store.release_lock(&name, "second").await.unwrap());
    assert!(store.release_lock(&name, "first").await.unwrap());
    assert!(!store.release_lock(&name, "first").await.unwrap());

    assert!(store.acquire_lock(&name, "second", MINUTE).await.unwrap());
    store.force_release_lock(&name).await.unwrap();
    assert_eq!(store.lock_owner(&name).await.unwrap(), None);
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn only_the_owner_refreshes_a_lock() {
    let store = store_with_locks(&infinispan().await);
    let name = key("refresh");

    assert!(!store.refresh_lock(&name, "owner", MINUTE).await.unwrap());

    assert!(
        store
            .acquire_lock(&name, "owner", Duration::from_secs(1))
            .await
            .unwrap()
    );
    assert!(!store.refresh_lock(&name, "other", MINUTE).await.unwrap());
    assert!(store.refresh_lock(&name, "owner", MINUTE).await.unwrap());
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert_eq!(
        store.lock_owner(&name).await.unwrap().as_deref(),
        Some("owner")
    );
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn an_abandoned_lock_expires() {
    let store = store_with_locks(&infinispan().await);
    let name = key("expire-lock");

    assert!(
        store
            .acquire_lock(&name, "gone", Duration::from_secs(1))
            .await
            .unwrap()
    );
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert!(store.acquire_lock(&name, "next", MINUTE).await.unwrap());
    assert!(!store.release_lock(&name, "gone").await.unwrap());
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn concurrent_acquires_have_one_winner() {
    let store = store_with_locks(&infinispan().await);
    let name = key("race");

    let tasks: Vec<_> = (0..8)
        .map(|owner| {
            let (store, name) = (store.clone(), name.clone());
            tokio::spawn(async move {
                store
                    .acquire_lock(&name, &owner.to_string(), MINUTE)
                    .await
                    .unwrap()
            })
        })
        .collect();
    let mut winners = 0;
    for task in tasks {
        winners += usize::from(task.await.unwrap());
    }

    assert_eq!(winners, 1);
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn locks_fail_without_a_lock_cache() {
    let store = InfinispanStore::new(infinispan().await.cache());

    assert!(
        store
            .acquire_lock(&key("no-locks"), "owner", MINUTE)
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "needs a live Infinispan server"]
async fn a_destroyed_session_stays_destroyed() {
    let store = InfinispanSessionStore::new(infinispan().await.session_cache());
    let id = key("session");
    let identity = Identity::default();

    store
        .write(&id, "payload".to_owned(), MINUTE, &identity, Write::New)
        .await
        .unwrap();
    assert_eq!(
        store.read(&id, MINUTE).await.unwrap().as_deref(),
        Some("payload")
    );

    store
        .write(
            &id,
            "updated".to_owned(),
            MINUTE,
            &identity,
            Write::Existing,
        )
        .await
        .unwrap();
    assert_eq!(
        store.read(&id, MINUTE).await.unwrap().as_deref(),
        Some("updated")
    );

    store.destroy(&id).await.unwrap();
    store
        .write(&id, "late".to_owned(), MINUTE, &identity, Write::Existing)
        .await
        .unwrap();
    assert_eq!(store.read(&id, MINUTE).await.unwrap(), None);
}

#[laravel::test(app = common::create_live)]
#[ignore = "needs a live Infinispan server"]
async fn the_cache_facade_uses_infinispan(app: Application) {
    let key = key("facade");

    laravel::cache::put(&key, 42, MINUTE).await.unwrap();
    assert_eq!(laravel::cache::get::<i64>(&key).await.unwrap(), Some(42));
    assert_eq!(laravel::cache::increment(&key, 1).await.unwrap(), Some(43));

    // The value really is in Infinispan, under the application's prefix.
    let prefixed = format!("{}{key}", app.config().cache.prefix);
    let infinispan = app.resolve::<Infinispan>().await;
    let raw = infinispan.cache().get(prefixed.as_bytes()).await.unwrap();
    assert_eq!(raw.as_deref(), Some(&b"43"[..]));
}

#[laravel::test(app = common::create_live)]
#[ignore = "needs a live Infinispan server"]
async fn the_cache_lock_api_uses_infinispan(_app: Application) {
    let name = key("facade-lock");
    let first = laravel::cache::lock(&name, MINUTE).unwrap();
    let second = laravel::cache::lock(&name, MINUTE).unwrap();

    assert!(first.acquire().await.unwrap());
    assert!(!second.acquire().await.unwrap());
    assert!(second.is_locked().await.unwrap());
    assert!(!second.is_owned().await.unwrap());

    assert!(first.release().await.unwrap());
    let value = second.get(async || Ok(42)).await.unwrap();
    assert_eq!(value, Some(42));
    assert!(!second.is_locked().await.unwrap());
}

async fn remember(session: Session) -> &'static str {
    session.put("color", "teal");
    "stored"
}

async fn recall(session: Session) -> String {
    session.get::<String>("color").unwrap_or_default()
}

fn create_with_session_routes() -> Application {
    common::configure_live()
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/remember", remember);
                route.get("/recall", recall);
            });
        })
        .create()
}

#[laravel::test(app = create_with_session_routes)]
#[ignore = "needs a live Infinispan server"]
async fn sessions_survive_between_requests(app: Application) {
    let first = app.get("/remember").await;
    first.assert_ok();

    app.get("/recall")
        .with_cookies_from(&first)
        .await
        .assert_ok()
        .assert_see("teal");
}
