use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::time::sleep;

pub async fn serve(
    listener: TcpListener,
    router: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
    drain_limit: Duration,
) -> io::Result<()> {
    let shutdown_started = Arc::new(Notify::new());
    let drain_limit_reached = {
        let shutdown_started = shutdown_started.clone();
        async move {
            shutdown_started.notified().await;
            sleep(drain_limit).await;
        }
    };
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    let server = axum::serve(listener, service).with_graceful_shutdown(async move {
        shutdown.await;
        shutdown_started.notify_one();
    });

    tokio::select! {
        result = server.into_future() => result,
        () = drain_limit_reached => {
            tracing::warn!("stopped before all requests were finished");
            Ok(())
        }
    }
}

pub fn internal_router() -> Router {
    Router::new().route("/healthz", get(|| async { "ok" }))
}

#[cfg(test)]
mod tests {
    use std::future::pending;
    use std::io::Write;
    use std::net::TcpStream;

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use http_body_util::BodyExt;
    use tokio::time::timeout;
    use tower::ServiceExt;

    use super::*;

    #[tokio::test]
    async fn healthz_answers_ok() {
        let request = Request::get("/healthz").body(Body::empty()).unwrap();

        let response = internal_router().oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.into_body().collect().await.unwrap().to_bytes(), "ok");
    }
    #[tokio::test]
    async fn an_unfinished_request_delays_shutdown_only_up_to_the_limit() {
        let request_started = Arc::new(Notify::new());
        let handler_reached = request_started.clone();
        let stalling_handler = || async move {
            handler_reached.notify_one();
            pending::<()>().await;
        };
        let router = Router::new().route("/stall", get(stalling_handler));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client.write_all(b"GET /stall HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();

        let shutdown = async move { request_started.notified().await };
        let server = serve(listener, router, shutdown, Duration::from_millis(50));

        timeout(Duration::from_secs(5), server).await.expect("the server is still running").unwrap();
    }
}
