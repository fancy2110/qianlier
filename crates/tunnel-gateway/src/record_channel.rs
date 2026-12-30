use proxy::TrafficRecord;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct QueuedTunnelRecord {
    pub record: TrafficRecord,
    pub dataset_generation: u64,
}

#[derive(Clone)]
pub struct TunnelRecordSender {
    sender: TunnelSenderKind,
    dataset_epoch: Arc<AtomicU64>,
}

#[derive(Clone)]
enum TunnelSenderKind {
    Stamped(mpsc::UnboundedSender<QueuedTunnelRecord>),
    Legacy(mpsc::UnboundedSender<TrafficRecord>),
}

#[derive(Debug, Clone, Copy)]
pub struct TunnelRecordSendError;

impl std::fmt::Display for TunnelRecordSendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("tunnel record receiver closed")
    }
}

impl TunnelRecordSender {
    pub fn new(
        sender: mpsc::UnboundedSender<QueuedTunnelRecord>,
        dataset_epoch: Arc<AtomicU64>,
    ) -> Self {
        Self {
            sender: TunnelSenderKind::Stamped(sender),
            dataset_epoch,
        }
    }

    pub fn legacy(sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self {
            sender: TunnelSenderKind::Legacy(sender),
            dataset_epoch: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn send(&self, record: TrafficRecord) -> Result<(), TunnelRecordSendError> {
        let dataset_generation = self.dataset_epoch.load(Ordering::Acquire);
        match &self.sender {
            TunnelSenderKind::Stamped(sender) => sender
                .send(QueuedTunnelRecord {
                    record,
                    dataset_generation,
                })
                .map_err(|_| TunnelRecordSendError),
            TunnelSenderKind::Legacy(sender) => {
                sender.send(record).map_err(|_| TunnelRecordSendError)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(path: &str) -> TrafficRecord {
        let request = proxy::RequestRecord {
            method: "GET".into(),
            uri: format!("https://epoch.test{path}"),
            scheme: Some("https".into()),
            host: Some("epoch.test".into()),
            path: path.into(),
            query: None,
            headers: Default::default(),
            body: None,
            content_type: None,
            content_length: None,
        };
        TrafficRecord::new(
            request,
            "127.0.0.1:10000".parse().expect("client address"),
            "127.0.0.1:443".parse().expect("server address"),
        )
    }

    #[test]
    fn ingress_sender_keeps_enqueue_epoch_across_clear_and_new_b() {
        let dataset_epoch = Arc::new(AtomicU64::new(31));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let sender = TunnelRecordSender::new(tx, dataset_epoch.clone());

        sender.send(record("/A")).expect("queue A");
        dataset_epoch.store(32, Ordering::Release);
        let old_a = rx.try_recv().expect("release A after clear");
        assert_eq!(old_a.dataset_generation, 31);
        assert_eq!(old_a.record.request.path, "/A");

        sender.send(record("/B")).expect("queue B");
        let new_b = rx.try_recv().expect("receive B");
        assert_eq!(new_b.dataset_generation, 32);
        assert_eq!(new_b.record.request.path, "/B");
    }
}
