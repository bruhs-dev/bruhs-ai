use super::*;
use std::time::Duration;
use tokio::sync::mpsc;

/// Decode only the newest complete authorized view per network read. Waiting
/// on the bounded receiver propagates pressure all the way back to the socket.
pub async fn receive<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    view: View,
    limit: usize,
    valid: impl Fn(&T) -> bool,
    tx: mpsc::Sender<Result<T, Error>>,
) {
    follow(
        |cursor| {
            let builder = request.try_clone();
            async move {
                builder
                    .ok_or(())?
                    .header(CURSOR, cursor)
                    .send()
                    .await
                    .map_err(|_| ())
            }
        },
        view,
        limit,
        valid,
        tx,
    )
    .await;
}

/// Retry only a read that confirmed its base or delivered a complete view.
/// A failed reconnect returns to the caller's normal snapshot/backoff path.
pub async fn follow<
    T: DeserializeOwned,
    E,
    F: std::future::Future<Output = Result<reqwest::Response, E>>,
>(
    open: impl Fn(String) -> F,
    mut view: View,
    limit: usize,
    valid: impl Fn(&T) -> bool,
    tx: mpsc::Sender<Result<T, Error>>,
) {
    let work = async {
        let mut reset = false;
        loop {
            let mut ready = false;
            let response = open(view.cursor().to_owned());
            match consume(response, &mut view, limit, &valid, &tx, &mut ready).await {
                Err(Error::Retry) if ready => {}
                Err(Error::Gap) if !reset => {
                    view = View::default();
                    reset = true;
                }
                result => return result,
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    };
    tokio::select! {
        ()=tx.closed()=>{},
        result=work=>if let Err(error)=result{let _=tx.send(Err(error)).await;},
    }
}

// Terminal controls must disconnect immediately when the stream goes away.
pub async fn receive_response<T: DeserializeOwned, E>(
    response: impl std::future::Future<Output = Result<reqwest::Response, E>>,
    mut view: View,
    limit: usize,
    valid: impl Fn(&T) -> bool,
    tx: mpsc::Sender<Result<T, Error>>,
) {
    let mut ready = false;
    tokio::select! {
        ()=tx.closed()=>{},
        result=consume(response,&mut view,limit,&valid,&tx,&mut ready)=>if let Err(error)=result{let _=tx.send(Err(error)).await;},
    }
}

async fn consume<T: DeserializeOwned, E>(
    response: impl std::future::Future<Output = Result<reqwest::Response, E>>,
    view: &mut View,
    limit: usize,
    valid: &impl Fn(&T) -> bool,
    tx: &mpsc::Sender<Result<T, Error>>,
    ready: &mut bool,
) -> Result<(), Error> {
    let mut response = tokio::time::timeout(Duration::from_secs(12), response)
        .await
        .map_err(|_| Error::Retry)?
        .map_err(|_| Error::Retry)?;
    if matches!(response.status().as_u16(), 401 | 403) {
        return Err(Error::Revoked);
    }
    if !response.status().is_success()
        || !response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(';').next() == Some("text/event-stream"))
    {
        return Err(Error::Retry);
    }
    let mut decoder = Decoder::default();

    let deadline = tokio::time::Instant::now() + Duration::from_secs(12);
    loop {
        let expiry = if !*ready {
            deadline
        } else {
            tokio::time::Instant::now() + Duration::from_secs(30)
        };
        let chunk = tokio::time::timeout_at(expiry, response.chunk())
            .await
            .map_err(|_| Error::Retry)?
            .map_err(|_| Error::Retry)?
            .ok_or(Error::Retry)?;
        let mut newest = None;
        let mut received = false;
        let result = decoder.feed(&chunk, limit, |event| {
            received = true;
            if let Some(value) = view.apply(event, limit, valid)? {
                newest = Some(value)
            }

            Ok(())
        });
        // A later corrupt frame in the same chunk must not advance the cursor
        // beyond the newest view actually delivered to the caller.
        if let Err(error) = result {
            *ready = false;
            return Err(error);
        }
        *ready |= received;
        if let Some(value) = newest {
            if tx.send(Ok(value)).await.is_err() {
                return Ok(());
            }
        }
    }
}
