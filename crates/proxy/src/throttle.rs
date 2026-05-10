use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ThrottleProfile {
    pub name: &'static str,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub latency_ms: u64,
    pub packet_loss_pct: f64,
}

const PRESET_56K: ThrottleProfile = ThrottleProfile {
    name: "56K Modem",
    download_bps: 5600,
    upload_bps: 2800,
    latency_ms: 300,
    packet_loss_pct: 2.0,
};

const PRESET_ISDN: ThrottleProfile = ThrottleProfile {
    name: "ISDN",
    download_bps: 12800,
    upload_bps: 12800,
    latency_ms: 100,
    packet_loss_pct: 1.0,
};

const PRESET_3G: ThrottleProfile = ThrottleProfile {
    name: "3G",
    download_bps: 384000,
    upload_bps: 128000,
    latency_ms: 150,
    packet_loss_pct: 0.5,
};

const PRESET_4G: ThrottleProfile = ThrottleProfile {
    name: "4G/LTE",
    download_bps: 12_000_000,
    upload_bps: 5_000_000,
    latency_ms: 50,
    packet_loss_pct: 0.0,
};

const PRESET_WIFI: ThrottleProfile = ThrottleProfile {
    name: "WiFi",
    download_bps: 50_000_000,
    upload_bps: 20_000_000,
    latency_ms: 5,
    packet_loss_pct: 0.0,
};

const PRESET_NO_LIMIT: ThrottleProfile = ThrottleProfile {
    name: "No Limit",
    download_bps: u64::MAX,
    upload_bps: u64::MAX,
    latency_ms: 0,
    packet_loss_pct: 0.0,
};

pub const PRESET_PROFILES: &[ThrottleProfile] = &[
    PRESET_56K,
    PRESET_ISDN,
    PRESET_3G,
    PRESET_4G,
    PRESET_WIFI,
    PRESET_NO_LIMIT,
];

#[derive(Debug, Clone)]
pub struct CustomProfile {
    pub name: String,
    pub download_bps: u64,
    pub upload_bps: u64,
    pub latency_ms: u64,
    pub packet_loss_pct: f64,
}

impl Default for CustomProfile {
    fn default() -> Self {
        Self {
            name: "Custom".to_string(),
            download_bps: 1_000_000,
            upload_bps: 500_000,
            latency_ms: 100,
            packet_loss_pct: 0.0,
        }
    }
}

struct TokenBucket {
    tokens: f64,
    capacity: f64,
    rate_bps: u64,
    last_refill: Instant,
}

impl TokenBucket {
    fn new(rate_bps: u64) -> Self {
        Self {
            tokens: rate_bps as f64,
            capacity: (rate_bps as f64).max(1.0),
            rate_bps,
            last_refill: Instant::now(),
        }
    }

    fn refill(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_refill).as_secs_f64();
        if elapsed > 0.0 && self.rate_bps < u64::MAX {
            self.tokens = (self.tokens + elapsed * self.rate_bps as f64).min(self.capacity);
        }
        self.last_refill = now;
    }

    fn consume(&mut self, bytes: u64) -> Duration {
        self.refill();
        let needed = bytes as f64;
        if self.tokens >= needed {
            self.tokens -= needed;
            Duration::ZERO
        } else if self.rate_bps == u64::MAX {
            self.tokens -= needed;
            Duration::ZERO
        } else {
            let deficit = needed - self.tokens;
            let wait_secs = deficit / self.rate_bps as f64;
            self.tokens = 0.0;
            Duration::from_secs_f64(wait_secs)
        }
    }
}

pub struct ThrottleEngine {
    enabled: bool,
    profile: CustomProfile,
    download_bucket: TokenBucket,
    upload_bucket: TokenBucket,
    host_buckets: HashMap<String, (TokenBucket, TokenBucket)>,
}

impl ThrottleEngine {
    pub fn new() -> Self {
        Self {
            enabled: false,
            profile: CustomProfile::default(),
            download_bucket: TokenBucket::new(u64::MAX),
            upload_bucket: TokenBucket::new(u64::MAX),
            host_buckets: HashMap::new(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_profile(&mut self, profile: CustomProfile) {
        self.download_bucket = TokenBucket::new(profile.download_bps);
        self.upload_bucket = TokenBucket::new(profile.upload_bps);
        self.profile = profile;
    }

    pub fn set_preset(&mut self, preset: &ThrottleProfile) {
        self.set_profile(CustomProfile {
            name: preset.name.to_string(),
            download_bps: preset.download_bps,
            upload_bps: preset.upload_bps,
            latency_ms: preset.latency_ms,
            packet_loss_pct: preset.packet_loss_pct,
        });
    }

    pub fn delay_for_download(&mut self, bytes: u64) -> Duration {
        if !self.enabled {
            return Duration::ZERO;
        }
        let bucket_delay = self.download_bucket.consume(bytes);
        let latency = Duration::from_millis(self.profile.latency_ms);
        bucket_delay.max(latency)
    }

    pub fn delay_for_upload(&mut self, bytes: u64) -> Duration {
        if !self.enabled {
            return Duration::ZERO;
        }
        self.upload_bucket.consume(bytes)
    }

    pub fn delay_for_host_download(&mut self, host: &str, bytes: u64) -> Duration {
        if !self.enabled {
            return Duration::ZERO;
        }
        let buckets = self
            .host_buckets
            .entry(host.to_string())
            .or_insert_with(|| {
                (
                    TokenBucket::new(self.profile.download_bps),
                    TokenBucket::new(self.profile.upload_bps),
                )
            });
        buckets.0.consume(bytes)
    }

    pub fn delay_for_host_upload(&mut self, host: &str, bytes: u64) -> Duration {
        if !self.enabled {
            return Duration::ZERO;
        }
        let buckets = self
            .host_buckets
            .entry(host.to_string())
            .or_insert_with(|| {
                (
                    TokenBucket::new(self.profile.download_bps),
                    TokenBucket::new(self.profile.upload_bps),
                )
            });
        buckets.1.consume(bytes)
    }

    pub fn current_profile_name(&self) -> &str {
        &self.profile.name
    }
}

impl Default for ThrottleEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_token_bucket_basic() {
        let mut bucket = TokenBucket::new(1000);
        let delay = bucket.consume(100);
        assert_eq!(delay, Duration::ZERO);
    }

    #[test]
    fn test_token_bucket_exhaustion() {
        let mut bucket = TokenBucket::new(100);
        bucket.consume(100);
        let delay = bucket.consume(50);
        assert!(delay > Duration::ZERO);
    }

    #[test]
    fn test_preset_profiles() {
        assert_eq!(PRESET_PROFILES.len(), 6);
        assert_eq!(PRESET_56K.download_bps, 5600);
        assert_eq!(PRESET_3G.latency_ms, 150);
        assert_eq!(PRESET_NO_LIMIT.download_bps, u64::MAX);
    }

    #[test]
    fn test_throttle_engine_disabled() {
        let mut engine = ThrottleEngine::new();
        engine.set_enabled(false);
        assert_eq!(engine.delay_for_download(1_000_000), Duration::ZERO);
    }

    #[test]
    fn test_throttle_engine_enabled() {
        let mut engine = ThrottleEngine::new();
        engine.set_enabled(true);
        engine.set_profile(CustomProfile {
            name: "Test".into(),
            download_bps: 1000,
            upload_bps: 500,
            latency_ms: 100,
            packet_loss_pct: 0.0,
        });
        let delay = engine.delay_for_download(2000);
        assert!(delay >= Duration::from_millis(100));
    }

    #[test]
    fn test_no_limit_profile() {
        let mut engine = ThrottleEngine::new();
        engine.set_enabled(true);
        engine.set_preset(&PRESET_NO_LIMIT);
        assert_eq!(engine.delay_for_download(10_000_000), Duration::ZERO);
    }
}
