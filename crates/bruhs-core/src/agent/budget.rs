//! Owner-declared duration and a terminal signal independent of output backpressure.

use super::{OrchestratorEvent, SendMessageError};
use std::task::{Context, Poll};
use tokio::sync::{mpsc, oneshot};

pub(super) fn deadline(
    seconds: Option<u64>,
) -> Result<Option<(tokio::time::Instant, u64)>, SendMessageError> {
    seconds
        .map(|seconds| {
            if seconds == 0 {
                return Err(SendMessageError::InvalidExecutionBudget);
            }
            std::time::Instant::now()
                .checked_add(std::time::Duration::from_secs(seconds))
                .map(|at| (tokio::time::Instant::from_std(at), seconds))
                .ok_or(SendMessageError::InvalidExecutionBudget)
        })
        .transpose()
}

pub(super) fn poll_next(
    output: &mut mpsc::Receiver<OrchestratorEvent>,
    terminal: &mut Option<oneshot::Receiver<OrchestratorEvent>>,
    finished: &mut bool,
    cx: &mut Context<'_>,
) -> Poll<Option<OrchestratorEvent>> {
    if *finished {
        return Poll::Ready(None);
    }
    let output_poll = output.poll_recv(cx);
    if let Poll::Ready(Some(event)) = output_poll {
        return Poll::Ready(Some(event));
    }
    if let Some(receiver) = terminal {
        use std::future::Future;
        match std::pin::Pin::new(receiver).poll(cx) {
            Poll::Ready(Ok(event)) => {
                *terminal = None;
                *finished = true;
                output.close();
                return Poll::Ready(Some(event));
            }
            Poll::Ready(Err(_)) => *terminal = None,
            Poll::Pending => return Poll::Pending,
        }
    }
    if matches!(output_poll, Poll::Ready(None)) {
        *finished = true;
        Poll::Ready(None)
    } else {
        Poll::Pending
    }
}

#[cfg(test)]
mod tests;
