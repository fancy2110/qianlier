use gpui::{App, Global};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tracing::{error, info};

pub struct ProxyService {
    proxy_runtime: Option<ProxyRuntime>,
    tokio_rt: Option<tokio::runtime::Runtime>,
    running: bool,
}

impl Global for ProxyService {}

impl ProxyService {
    pub fn init(cx: &mut App) {
        cx.set_global::<ProxyService>(ProxyService {
            proxy_runtime: None,
            tokio_rt: None,
            running: false,
        });
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn start(&mut self, config: ProxyConfig) -> Result<(), String> {
        if self.running {
            info!("Proxy is already running, stopping first");
            self.stop();
        }

        let rt = tokio::runtime::Runtime::new().map_err(|e| {
            let msg = format!("Failed to create tokio runtime: {}", e);
            error!("{}", msg);
            msg
        })?;

        let options = ProxyOptions::new(config);

        let proxy_rt = rt
            .block_on(async { ProxyRuntime::new(options).await })
            .map_err(|e| {
                let msg = format!("Failed to create proxy runtime: {}", e);
                error!("{}", msg);
                msg
            })?;

        let receiver = rt
            .block_on(async { proxy_rt.run().await })
            .map_err(|e| {
                let msg = format!("Failed to start proxy server: {}", e);
                error!("{}", msg);
                msg
            })?;

        rt.spawn(async move {
            let mut rx = receiver;
            while (rx.recv().await).is_some() {}
            info!("Proxy traffic receiver closed");
        });

        self.proxy_runtime = Some(proxy_rt);
        self.tokio_rt = Some(rt);
        self.running = true;

        info!("Proxy service started successfully");
        Ok(())
    }

    pub fn stop(&mut self) {
        if !self.running {
            return;
        }

        info!("Stopping proxy service...");

        if let Some(ref rt) = self.proxy_runtime {
            rt.shutdown();
        }

        self.proxy_runtime.take();
        self.tokio_rt.take();
        self.running = false;

        info!("Proxy service stopped");
    }
}
