use std::error::Error;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{self, Poll};

use azure_core::async_runtime::{AbortableTask, AsyncRuntime, SpawnedTask, TaskFuture};
use azure_core::time::Duration;
use laravel::context::Context;
use tokio::task::JoinHandle;

/// Runs the tasks the Azure SDK spawns, such as Blob Storage's parallel downloads and Event Hubs'
/// token refreshes, in the context of the task that spawns them, as `laravel::task::spawn` does,
/// so their requests go through Laravel's HTTP client too. The SDK's runtime is the process's,
/// so the first [`Azure`](crate::Azure) installs it, unless the application installed its own.
pub(crate) fn install() {
    let _ = azure_core::async_runtime::set_async_runtime(Arc::new(LaravelRuntime));
}

struct LaravelRuntime;

impl AsyncRuntime for LaravelRuntime {
    fn spawn(&self, task: TaskFuture) -> SpawnedTask {
        let handle = match Context::current() {
            Some(_) => laravel::task::spawn(task),
            None => tokio::spawn(task),
        };

        Box::pin(Task(handle))
    }

    fn sleep(&self, duration: Duration) -> TaskFuture {
        Box::pin(tokio::time::sleep(duration.try_into().unwrap_or_default()))
    }

    fn yield_now(&self) -> TaskFuture {
        Box::pin(tokio::task::yield_now())
    }
}

struct Task(JoinHandle<()>);

impl Future for Task {
    type Output = Result<(), Box<dyn Error + Send>>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll(cx)
            .map_err(|error| Box::new(error) as Box<dyn Error + Send>)
    }
}

impl AbortableTask for Task {
    fn abort(&self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use laravel::testing::prelude::Application;

    use super::*;

    #[laravel::test]
    async fn a_task_the_sdk_spawns_keeps_the_application() {
        install();
        let app = Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .create();

        let inside = app
            .scope(async || {
                let (sender, receiver) = tokio::sync::oneshot::channel();
                azure_core::async_runtime::get_async_runtime()
                    .spawn(Box::pin(async move {
                        sender.send(Context::current().is_some()).unwrap();
                    }))
                    .await
                    .unwrap();
                receiver.await.unwrap()
            })
            .await;

        assert!(inside);
    }
}
