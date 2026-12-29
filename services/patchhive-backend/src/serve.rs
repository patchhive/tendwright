use axum::Router;
use std::{future::Future, net::SocketAddr, time::Duration};
use tokio::{net::TcpListener, sync::oneshot};

/// Serve until `shutdown` resolves, then let open requests finish for up to `grace`.
///
/// An open event stream never finishes by itself, so without an end to the wait one
/// browser tab kept the process alive until it was killed.
pub async fn until_shutdown(
    listener: TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
    grace: Duration,
) -> std::io::Result<()> {
    let (draining, drain_started) = oneshot::channel();
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    let serve = axum::serve(listener, app).with_graceful_shutdown(async {
        shutdown.await;
        let _ = draining.send(());
    });
    let deadline = async {
        if drain_started.await.is_err() {
            std::future::pending::<()>().await;
        }
        tokio::time::sleep(grace).await;
    };
    tokio::select! {
        result = async { serve.await } => result,
        () = deadline => {
            tracing::warn!("requests still open after the shutdown grace period; stopping anyway");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tokio::{io::AsyncWriteExt, sync::Notify, time::timeout};

    #[tokio::test]
    async fn a_request_that_never_ends_does_not_block_shutdown() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let started = Arc::new(Notify::new());
        let handler_started = started.clone();
        let app = Router::new().fallback(move || async move {
            handler_started.notify_one();
            std::future::pending::<()>().await;
        });
        let (stop, stopped) = oneshot::channel::<()>();
        let shutdown = async {
            let _ = stopped.await;
        };
        let server = tokio::spawn(until_shutdown(
            listener,
            app,
            shutdown,
            Duration::from_millis(50),
        ));
        let mut client = tokio::net::TcpStream::connect(addr).await.unwrap();
        client
            .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .await
            .unwrap();
        started.notified().await;
        stop.send(()).unwrap();
        let ended = timeout(Duration::from_secs(5), server).await;
        ended.expect("server stops").unwrap().unwrap();
    }
}
