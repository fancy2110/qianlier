use rand::Rng;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct Upstream {
    pub host: String,
    pub port: u16,
    pub weight: u32,
    pub id: String,
}

impl Upstream {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        let host = host.into();
        let id = format!("{}:{}", host, port);
        Self {
            host,
            port,
            weight: 1,
            id,
        }
    }

    pub fn with_weight(mut self, weight: u32) -> Self {
        self.weight = weight;
        self
    }

    pub fn addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Debug, Clone)]
pub struct UpstreamConfig {
    pub upstreams: Vec<Upstream>,
    pub strategy: LoadBalanceStrategy,
}

impl Default for UpstreamConfig {
    fn default() -> Self {
        Self {
            upstreams: Vec::new(),
            strategy: LoadBalanceStrategy::FixToFirst,
        }
    }
}

impl UpstreamConfig {
    pub fn single(host: impl Into<String>, port: u16) -> Self {
        Self {
            upstreams: vec![Upstream::new(host, port)],
            strategy: LoadBalanceStrategy::FixToFirst,
        }
    }

    pub fn multiple(upstreams: Vec<Upstream>, strategy: LoadBalanceStrategy) -> Self {
        Self {
            upstreams,
            strategy,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.upstreams.is_empty()
    }

    pub fn len(&self) -> usize {
        self.upstreams.len()
    }

    pub fn get(&self, index: usize) -> Option<&Upstream> {
        self.upstreams.get(index)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadBalanceStrategy {
    FixToFirst,
    RoundRobin,
    Random,
    StickyCookie,
}

impl Default for LoadBalanceStrategy {
    fn default() -> Self {
        Self::RoundRobin
    }
}

impl LoadBalanceStrategy {
    pub fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "round_robin" | "roundrobin" => Self::RoundRobin,
            "random" => Self::Random,
            "sticky_cookie" | "stickycookie" => Self::StickyCookie,
            _ => Self::FixToFirst,
        }
    }
}

impl std::fmt::Display for LoadBalanceStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FixToFirst => write!(f, "FixToFirst"),
            Self::RoundRobin => write!(f, "RoundRobin"),
            Self::Random => write!(f, "Random"),
            Self::StickyCookie => write!(f, "StickyCookie"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum LoadBalance {
    FixToFirst,
    RoundRobin(RoundRobin),
    Random(RandomBalance),
}

impl Default for LoadBalance {
    fn default() -> Self {
        Self::FixToFirst
    }
}

impl LoadBalance {
    pub fn new(strategy: LoadBalanceStrategy, num_upstreams: usize) -> Self {
        match strategy {
            LoadBalanceStrategy::FixToFirst => Self::FixToFirst,
            LoadBalanceStrategy::RoundRobin => Self::RoundRobin(RoundRobin::new(num_upstreams)),
            LoadBalanceStrategy::Random => Self::Random(RandomBalance::new(num_upstreams)),
            LoadBalanceStrategy::StickyCookie => Self::RoundRobin(RoundRobin::new(num_upstreams)),
        }
    }

    pub fn select(&self) -> usize {
        match self {
            Self::FixToFirst => 0,
            Self::RoundRobin(rr) => rr.next(),
            Self::Random(rb) => rb.next(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RoundRobin {
    ptr: Arc<AtomicUsize>,
    num_upstreams: usize,
}

impl RoundRobin {
    pub fn new(num_upstreams: usize) -> Self {
        Self {
            ptr: Arc::new(AtomicUsize::new(0)),
            num_upstreams,
        }
    }

    pub fn next(&self) -> usize {
        if self.num_upstreams == 0 {
            return 0;
        }
        let current = self.ptr.load(Ordering::Relaxed);
        let next = if current < self.num_upstreams - 1 {
            self.ptr.fetch_add(1, Ordering::Relaxed)
        } else {
            self.ptr.store(0, Ordering::Relaxed);
            current
        };
        next
    }
}

#[derive(Debug, Clone)]
pub struct RandomBalance {
    num_upstreams: usize,
}

impl RandomBalance {
    pub fn new(num_upstreams: usize) -> Self {
        Self { num_upstreams }
    }

    pub fn next(&self) -> usize {
        if self.num_upstreams == 0 {
            return 0;
        }
        let mut rng = rand::rng();
        rng.random_range(0..self.num_upstreams)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_upstream_creation() {
        let upstream = Upstream::new("example.com", 8080);
        assert_eq!(upstream.host, "example.com");
        assert_eq!(upstream.port, 8080);
        assert_eq!(upstream.addr(), "example.com:8080");
    }

    #[test]
    fn test_upstream_with_weight() {
        let upstream = Upstream::new("example.com", 8080).with_weight(5);
        assert_eq!(upstream.weight, 5);
    }

    #[test]
    fn test_round_robin() {
        let rr = RoundRobin::new(3);
        assert_eq!(rr.next(), 0);
        assert_eq!(rr.next(), 1);
        assert_eq!(rr.next(), 2);
        assert_eq!(rr.next(), 0);
        assert_eq!(rr.next(), 1);
    }

    #[test]
    fn test_random_balance() {
        let rb = RandomBalance::new(5);
        for _ in 0..20 {
            let idx = rb.next();
            assert!(idx < 5);
        }
    }

    #[test]
    fn test_load_balance_fix_to_first() {
        let lb = LoadBalance::new(LoadBalanceStrategy::FixToFirst, 3);
        assert_eq!(lb.select(), 0);
        assert_eq!(lb.select(), 0);
    }

    #[test]
    fn test_load_balance_round_robin() {
        let lb = LoadBalance::new(LoadBalanceStrategy::RoundRobin, 3);
        assert_eq!(lb.select(), 0);
        assert_eq!(lb.select(), 1);
        assert_eq!(lb.select(), 2);
        assert_eq!(lb.select(), 0);
    }

    #[test]
    fn test_load_balance_strategy_from_str() {
        assert_eq!(
            LoadBalanceStrategy::from_str("round_robin"),
            LoadBalanceStrategy::RoundRobin
        );
        assert_eq!(
            LoadBalanceStrategy::from_str("random"),
            LoadBalanceStrategy::Random
        );
        assert_eq!(
            LoadBalanceStrategy::from_str("sticky_cookie"),
            LoadBalanceStrategy::StickyCookie
        );
        assert_eq!(
            LoadBalanceStrategy::from_str("unknown"),
            LoadBalanceStrategy::FixToFirst
        );
    }

    #[test]
    fn test_upstream_config() {
        let config = UpstreamConfig::single("localhost", 3000);
        assert_eq!(config.len(), 1);
        assert!(!config.is_empty());

        let empty = UpstreamConfig::default();
        assert!(empty.is_empty());
    }
}
