use super::super::server_client::{Screencast, ScreencastEvent};
use bruhs_models::local_tools::ComputerInput;
use bruhs_peel::{ComputerFeed, FeedConnector, ScreenUpdate};
use std::{future::Future, pin::Pin, sync::Arc};
use tokio::runtime::Handle;

struct Browser {
    handle: Handle,
    stream: Screencast,
}

pub(super) fn connector(handle: Handle) -> FeedConnector {
    Arc::new(move |id| {
        let client = super::owner().ok()?.local_owner_client().ok()?;
        client.owner_token()?;
        let stream = handle.block_on(client.screencast(id)).ok()?;
        Some(Arc::new(Browser {
            handle: handle.clone(),
            stream,
        }))
    })
}

fn frame(bytes: Vec<u8>) -> ScreenUpdate {
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(bruhs_models::logic::attachments::MAX_IMAGE_TOTAL_BYTES);
    reader.limits(limits);
    if reader.decode().is_ok() {
        ScreenUpdate::Frame(bytes.into())
    } else {
        ScreenUpdate::Closed
    }
}

impl ComputerFeed for Browser {
    fn next(&self) -> Pin<Box<dyn Future<Output = ScreenUpdate> + Send + '_>> {
        Box::pin(async move {
            match self.stream.events.recv().await {
                Ok(ScreencastEvent::Frame(bytes)) => self
                    .handle
                    .spawn_blocking(move || frame(bytes))
                    .await
                    .unwrap_or(ScreenUpdate::Closed),
                Ok(ScreencastEvent::State(state)) => ScreenUpdate::State(state),
                Err(_) | Ok(ScreencastEvent::Closed | ScreencastEvent::Error(_)) => {
                    ScreenUpdate::Closed
                }
            }
        })
    }
    fn send(&self, input: ComputerInput) {
        self.stream.send(input);
    }
    fn ack(&self) {
        self.stream.ack();
    }
}

#[cfg(test)]
#[path = "screen/tests.rs"]
mod tests;
