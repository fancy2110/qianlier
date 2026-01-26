use std::future::Future;
use tokio::runtime::Handle;

#[derive(Clone)]
pub struct LocalExecutor {
    runtime_handle: Handle,
}

impl LocalExecutor {
    pub fn new(runtime_handle: Handle) -> Self {
        Self { runtime_handle }
    }

    pub fn current() -> Self {
        Self {
            runtime_handle: Handle::current(),
        }
    }

    pub fn handle(&self) -> &Handle {
        &self.runtime_handle
    }

    pub fn spawn<F>(&self, future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.runtime_handle.spawn(future)
    }
}

impl<F> hyper::rt::Executor<F> for LocalExecutor
where
    F: Future + Send + 'static,
    F::Output: Send,
{
    fn execute(&self, fut: F) {
        self.runtime_handle.spawn(fut);
    }
}

impl Default for LocalExecutor {
    fn default() -> Self {
        Self::current()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TokioTimer;

impl hyper::rt::Timer for TokioTimer {
    fn sleep(&self, duration: std::time::Duration) -> std::pin::Pin<Box<dyn hyper::rt::Sleep>> {
        Box::pin(TokioSleep {
            inner: tokio::time::sleep(duration),
        })
    }

    fn sleep_until(
        &self,
        deadline: std::time::Instant,
    ) -> std::pin::Pin<Box<dyn hyper::rt::Sleep>> {
        Box::pin(TokioSleep {
            inner: tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)),
        })
    }
}

pin_project_lite::pin_project! {
    pub struct TokioSleep {
        #[pin]
        inner: tokio::time::Sleep,
    }
}

impl std::future::Future for TokioSleep {
    type Output = ();

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        self.project().inner.poll(cx)
    }
}

impl hyper::rt::Sleep for TokioSleep {}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::rt::Timer;

    #[tokio::test]
    async fn test_local_executor() {
        let executor = LocalExecutor::current();
        let handle = executor.spawn(async { 42 });
        let result = handle.await.expect("task should complete");
        assert_eq!(result, 42);
    }

    #[tokio::test]
    async fn test_tokio_timer() {
        use std::time::Duration;

        let timer = TokioTimer;
        let sleep = timer.sleep(Duration::from_millis(10));
        sleep.await;
    }
}
