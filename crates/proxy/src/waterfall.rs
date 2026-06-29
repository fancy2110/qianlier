use crate::record::TimingRecord;

#[derive(Debug, Clone)]
pub struct WaterfallBar {
    pub label: &'static str,
    pub start_ms: u64,
    pub duration_ms: u64,
    pub color: &'static str,
}

pub fn build_waterfall(timing: &TimingRecord) -> Vec<WaterfallBar> {
    let start = timing.start_time;
    let mut bars = Vec::new();
    let mut cursor = start;

    if let Some(dns_end) = timing.dns_end {
        bars.push(WaterfallBar {
            label: "DNS",
            start_ms: 0,
            duration_ms: dns_end - start,
            color: "#8B5CF6",
        });
        cursor = dns_end;
    }
    if let Some(connect_end) = timing.connect_end {
        bars.push(WaterfallBar {
            label: "TCP",
            start_ms: cursor - start,
            duration_ms: connect_end - cursor,
            color: "#F59E0B",
        });
        cursor = connect_end;
    }
    if let Some(tls_end) = timing.tls_end {
        bars.push(WaterfallBar {
            label: "TLS",
            start_ms: cursor - start,
            duration_ms: tls_end - cursor,
            color: "#EF4444",
        });
        cursor = tls_end;
    }
    if let Some(ttfb) = timing.ttfb {
        if let Some(req_time) = timing.request_time {
            bars.push(WaterfallBar {
                label: "Wait",
                start_ms: cursor - start,
                duration_ms: ttfb - req_time,
                color: "#3B82F6",
            });
        }
        if let Some(end_time) = timing.end_time {
            bars.push(WaterfallBar {
                label: "Transfer",
                start_ms: ttfb - start,
                duration_ms: end_time - ttfb,
                color: "#10B981",
            });
        }
    }

    bars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_waterfall_basic() {
        let t = TimingRecord {
            start_time: 1000,
            dns_end: Some(1010),
            connect_end: Some(1020),
            tls_end: Some(1035),
            request_time: Some(1040),
            ttfb: Some(1100),
            response_time: None,
            end_time: Some(1150),
            total_duration_ms: Some(150),
        };
        let bars = build_waterfall(&t);
        assert_eq!(bars.len(), 5);
        assert_eq!(bars[0].label, "DNS");
        assert_eq!(bars[0].duration_ms, 10);
        assert_eq!(bars[1].label, "TCP");
        assert_eq!(bars[2].label, "TLS");
        assert_eq!(bars[3].label, "Wait");
        assert_eq!(bars[4].label, "Transfer");
    }
}
