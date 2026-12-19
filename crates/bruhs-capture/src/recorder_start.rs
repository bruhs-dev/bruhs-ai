//! Join failed recorder startups before releasing the capture reservation.
//! Readiness carries no error: the worker result is the single error authority.

use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;

#[derive(Debug)]
pub enum StartupError<E> {
    Worker(E),
    Panicked,
    ExitedBeforeReady,
}

pub fn await_ready<E>(
    ready: Receiver<()>,
    worker: JoinHandle<Result<(), E>>,
) -> Result<JoinHandle<Result<(), E>>, StartupError<E>> {
    if ready.recv().is_ok() {
        return Ok(worker);
    }
    match worker.join() {
        Ok(Err(error)) => Err(StartupError::Worker(error)),
        Ok(Ok(())) => Err(StartupError::ExitedBeforeReady),
        Err(_) => Err(StartupError::Panicked),
    }
}

#[cfg(test)]
mod tests;
