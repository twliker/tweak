//! 화면 스레드의 스케줄러와 막히는 Drive 요청 사이. 요청은 백그라운드 스레드에서 하고, 취소하면 기다리지 않고 돌아온다.

use std::cell::RefCell;
use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Poll, Waker};

use gpui_kit::BackgroundExecutor;
use serde_json::Value;
use tw_sync::SyncError;
use tw_sync::coordinator::{Check, LocalFuture, Transport};
use tw_sync::drive::{DriveFile, GoogleDrive, Metrics, Scan, Uploaded};

pub struct DriveTransport {
    drive: Arc<GoogleDrive>,
    executor: BackgroundExecutor,
    waiting: RefCell<Vec<Waker>>,
}

impl DriveTransport {
    pub fn new(drive: Arc<GoogleDrive>, executor: BackgroundExecutor) -> Self {
        Self {
            drive,
            executor,
            waiting: RefCell::default(),
        }
    }

    /// `epoch`에 시작한 작업. 그 뒤 취소하면 결과를 버린다.
    async fn run<T: Send + Unpin + 'static>(
        &self,
        epoch: u64,
        work: impl FnOnce(&GoogleDrive) -> Result<T, SyncError> + Send + 'static,
    ) -> Result<T, SyncError> {
        let drive = self.drive.clone();
        let mut task = self.executor.spawn(async move { work(&drive) });
        poll_fn(move |cx| {
            if self.drive.epoch() != epoch {
                return Poll::Ready(Err(SyncError::cancelled()));
            }
            if let Poll::Ready(r) = Pin::new(&mut task).poll(cx) {
                return Poll::Ready(r);
            }
            let mut waiting = self.waiting.borrow_mut();
            if !waiting.iter().any(|w| w.will_wake(cx.waker())) {
                waiting.push(cx.waker().clone());
            }
            Poll::Pending
        })
        .await
    }
}

impl Transport for DriveTransport {
    fn scan(&self, cursor: Option<String>) -> LocalFuture<'_, Result<Scan, SyncError>> {
        let epoch = self.drive.epoch();
        Box::pin(self.run(epoch, move |d| d.scan(epoch, cursor.as_deref())))
    }

    fn download(&self, file: DriveFile) -> LocalFuture<'_, Result<Value, SyncError>> {
        let epoch = self.drive.epoch();
        Box::pin(self.run(epoch, move |d| d.download(epoch, &file)))
    }

    fn allocate(&self) -> LocalFuture<'_, Result<String, SyncError>> {
        let epoch = self.drive.epoch();
        Box::pin(self.run(epoch, move |d| d.allocate(epoch)))
    }

    fn upload(
        &self,
        id: String,
        envelope: Arc<Value>,
        existing: bool,
        expected_version: Option<String>,
        before_send: Check,
    ) -> LocalFuture<'_, Result<Uploaded, SyncError>> {
        let epoch = self.drive.epoch();
        Box::pin(async move {
            let prepared = self
                .run(epoch, move |d| {
                    d.prepare_upload(epoch, &id, &envelope, existing, expected_version.as_deref())
                })
                .await?;
            before_send()?;
            self.run(epoch, move |d| d.send_upload(prepared)).await
        })
    }

    fn cancel(&self) {
        self.drive.cancel();
        for w in self.waiting.borrow_mut().drain(..) {
            w.wake();
        }
    }

    fn metrics(&self) -> Metrics {
        self.drive.metrics()
    }
}
