use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http::{Request, Response};

#[cfg(feature = "cache")]
use lru::LruCache;

#[derive(Debug, Clone)]
pub struct CacheEntry {
    pub status: http::StatusCode,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Bytes,
    pub cached_at: Instant,
    pub ttl: Duration,
}

impl CacheEntry {
    pub fn is_expired(&self) -> bool {
        self.cached_at.elapsed() >= self.ttl
    }
}

#[derive(Debug, Clone)]
pub struct CacheConfig {
    pub enabled: bool,
    pub max_entries: usize,
    pub default_ttl_secs: u64,
    pub max_body_size: usize,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_entries: 1000,
            default_ttl_secs: 300,
            max_body_size: 65536,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct InMemoryCache {
    #[cfg(feature = "cache")]
    inner: Arc<Mutex<LruCache<String, CacheEntry>>>,
    #[cfg(not(feature = "cache"))]
    inner: Arc<Mutex<HashMap<String, CacheEntry>>>,
    config: CacheConfig,
}

impl InMemoryCache {
    pub fn new(config: CacheConfig) -> Self {
        #[cfg(feature = "cache")]
        {
            Self {
                inner: Arc::new(Mutex::new(LruCache::new(
                    NonZeroUsize::new(config.max_entries.max(1)).unwrap(),
                ))),
                config,
            }
        }
        #[cfg(not(feature = "cache"))]
        {
            Self {
                inner: Arc::new(Mutex::new(HashMap::new())),
                config,
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<CacheEntry> {
        let mut lock = self.inner.lock().ok()?;
        let entry = lock.get(key)?;
        if entry.is_expired() {
            lock.remove(key);
            return None;
        }
        Some(entry.clone())
    }

    pub fn put(&self, key: &str, entry: CacheEntry) {
        if let Ok(mut lock) = self.inner.lock() {
            #[cfg(feature = "cache")]
            lock.put(key.to_string(), entry);
            #[cfg(not(feature = "cache"))]
            {
                if lock.len() >= self.config.max_entries {
                    if let Some(oldest_key) = lock.keys().next().cloned() {
                        lock.remove(&oldest_key);
                    }
                }
                lock.insert(key.to_string(), entry);
            }
        }
    }

    pub fn evict(&self, key: &str) {
        if let Ok(mut lock) = self.inner.lock() {
            lock.remove(key);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut lock) = self.inner.lock() {
            lock.clear();
        }
    }

    pub fn len(&self) -> usize {
        self.inner.lock().map(|l| l.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn config(&self) -> &CacheConfig {
        &self.config
    }
}

pub fn build_cache_key<B>(req: &Request<B>) -> String {
    let uri = req.uri();
    format!("{}:{}", req.method().as_str(), uri)
}

pub fn is_cacheable(status: http::StatusCode, _headers: &http::HeaderMap) -> bool {
    if !status.is_success() {
        return false;
    }
    matches!(
        status,
        http::StatusCode::OK
            | http::StatusCode::NOT_MODIFIED
            | http::StatusCode::MOVED_PERMANENTLY
            | http::StatusCode::PERMANENT_REDIRECT
    )
}

pub fn extract_response_entry<B>(res: &Response<B>, body: Bytes, ttl: Duration) -> CacheEntry
where
    B: AsRef<[u8]>,
{
    let headers = res
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), vec![v.to_str().unwrap_or("").to_string()]))
        .collect();

    CacheEntry {
        status: res.status(),
        headers,
        body,
        cached_at: Instant::now(),
        ttl,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cache_put_and_get() {
        let config = CacheConfig {
            enabled: true,
            max_entries: 100,
            default_ttl_secs: 60,
            max_body_size: 65536,
        };
        let cache = InMemoryCache::new(config);

        let entry = CacheEntry {
            status: http::StatusCode::OK,
            headers: HashMap::new(),
            body: Bytes::from("cached body"),
            cached_at: Instant::now(),
            ttl: Duration::from_secs(60),
        };

        cache.put("test_key", entry.clone());
        assert_eq!(cache.len(), 1);

        let retrieved = cache.get("test_key");
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().body, Bytes::from("cached body"));
    }

    #[test]
    fn test_cache_eviction() {
        let config = CacheConfig {
            enabled: true,
            max_entries: 100,
            default_ttl_secs: 60,
            max_body_size: 65536,
        };
        let cache = InMemoryCache::new(config);

        let entry = CacheEntry {
            status: http::StatusCode::OK,
            headers: HashMap::new(),
            body: Bytes::from("data"),
            cached_at: Instant::now(),
            ttl: Duration::from_secs(60),
        };

        cache.put("key", entry);
        assert_eq!(cache.len(), 1);

        cache.evict("key");
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn test_cache_expired() {
        let config = CacheConfig {
            enabled: true,
            max_entries: 100,
            default_ttl_secs: 0,
            max_body_size: 65536,
        };
        let cache = InMemoryCache::new(config);

        let entry = CacheEntry {
            status: http::StatusCode::OK,
            headers: HashMap::new(),
            body: Bytes::from("expired"),
            cached_at: Instant::now() - Duration::from_secs(1),
            ttl: Duration::from_secs(0),
        };

        cache.put("key", entry);
        assert!(cache.get("key").is_none());
    }

    #[test]
    fn test_build_cache_key() {
        let req = Request::builder()
            .method("GET")
            .uri("https://example.com/api/data")
            .body(())
            .unwrap();
        let key = build_cache_key(&req);
        assert_eq!(key, "GET:https://example.com/api/data");
    }

    #[test]
    fn test_is_cacheable() {
        assert!(is_cacheable(http::StatusCode::OK, &http::HeaderMap::new()));
        assert!(!is_cacheable(
            http::StatusCode::NOT_FOUND,
            &http::HeaderMap::new()
        ));
        assert!(!is_cacheable(
            http::StatusCode::INTERNAL_SERVER_ERROR,
            &http::HeaderMap::new()
        ));
    }
}
