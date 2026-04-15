use std::sync::{Arc, Mutex};

use gpui::{App, Global, Subscription};
use proxy::{ProxyConfig, ProxyRuntime, start_proxy, TrafficRecord};
use settings::DaoSettings;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tracing::{debug, error, info};

pub struct ProxyService {
    is_running: bool,
    runtime: Option<ProxyRuntime>,
    tokio_handle: Handle,
    _subscriptions: Vec<Subscription>,
    traffic_sender: Option<mpsc::UnboundedSender<TrafficRecord>>,
    traffic_receiver: Option<mpsc::UnboundedReceiver<TrafficRecord>>,
}

impl Global for ProxyService {}

impl ProxyService {
    pub fn init(cx: &mut App) {
        let tokio_handle = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to build tokio runtime")
            .handle()
            .clone();

        let (traffic_sender, traffic_receiver) = mpsc::unbounded_channel();

        let service = Self {
            is_running: false,
            runtime: None,
            tokio_handle,
            _subscriptions: vec![],
            traffic_sender: Some(traffic_sender),
            traffic_receiver: Some(traffic_receiver),
        };

        cx.set_global::<ProxyService>(service);

        // Listen for DaoSettings changes
        let subscription = cx.observe_global::<DaoSettings>(|cx| {
            // Get proxy service and check if it's running
            let is_running = ProxyService::global(cx).is_running();
            if is_running {
                // Stop the service first
                ProxyService::global_mut(cx).stop();
                // Create a new scope to avoid multiple mutable borrows
                {
                    let mut proxy_service = ProxyService::global_mut(cx);
                    proxy_service.start();
                }
            }
        });

        let mut proxy_service = ProxyService::global_mut(cx);
        proxy_service._subscriptions.push(subscription);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    pub fn start(&mut self) {
        if self.is_running {
            return;
        }

        info!("Starting proxy service...");

        // Get settings from global
        let settings = DaoSettings::default();
        
        // Then get other fields from self
        let tokio_handle = self.tokio_handle.clone();
        let traffic_sender = self.traffic_sender.clone();

        tokio_handle.spawn(async move {
            let config = ProxyConfig::from_dao_settings(&settings);
            let options = proxy::ProxyOptions::new(config);

            match start_proxy(options).await {
                Ok(runtime) => {
                    info!("Proxy service started successfully");
                    
                    // Start traffic receiver
                    let traffic_receiver = runtime.run().await;
                    if let Ok(mut receiver) = traffic_receiver {
                        // Process traffic records
                        while let Some(record) = receiver.recv().await {
                            debug!("Received traffic record: {:?}", record);
                            // Send record to UI
                            if let Some(sender) = &traffic_sender {
                                if sender.send(record).is_err() {
                                    debug!("Failed to send traffic record to UI");
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    error!("Failed to start proxy service: {}", e);
                }
            }
        });

        self.is_running = true;
    }

    pub fn traffic_receiver(&mut self) -> Option<mpsc::UnboundedReceiver<TrafficRecord>> {
        self.traffic_receiver.take()
    }

    pub fn stop(&mut self) {
        if !self.is_running {
            return;
        }

        info!("Stopping proxy service...");

        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown();
        }

        self.is_running = false;
        info!("Proxy service stopped");
    }

    pub fn restart(&mut self) {
        self.stop();
        // Create a new scope to avoid multiple mutable borrows
        {
            self.start();
        }
    }

    pub fn is_running(&self) -> bool {
        self.is_running
    }
}