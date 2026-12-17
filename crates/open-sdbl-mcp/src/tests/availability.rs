use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn gateway_fixture() -> (Router, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = fixture();
    app.gateway.port = listener.local_addr().unwrap().port();
    (
        transport::router(Arc::new(app), vec!["localhost".to_owned()], TOKEN.into()),
        listener,
    )
}

// Exercise the driver's actual startup error path, including verbose server details.
async fn refuse(listener: &TcpListener, state: &str, message: &str) {
    let (mut stream, _) =
        tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
            .await
            .expect("gateway connection")
            .unwrap();
    let len = stream.read_u32().await.unwrap();
    assert!((8..8192).contains(&len));
    let mut startup = vec![0; len as usize - 4];
    stream.read_exact(&mut startup).await.unwrap();
    let body = format!("SFATAL\0C{state}\0M{message}\0Dprivate-detail\0\0");
    stream.write_u8(b'E').await.unwrap();
    stream.write_u32((4 + body.len()) as u32).await.unwrap();
    stream.write_all(body.as_bytes()).await.unwrap();
}

async fn call(router: &Router, path: &str, body: Value) -> (u16, Value) {
    request_on(router.clone(), path, body, Some(TOKEN), "localhost", false).await
}

#[tokio::test]
async fn startup_errors_are_safe_and_consistent_across_transports() {
    let (router, listener) = gateway_fixture().await;
    for (state, expected, status) in [
        ("08006", "database_unavailable", 503),
        ("28P01", "authentication_failed", 503),
        ("28000", "authentication_failed", 503),
        ("53300", "connection_pool_exhausted", 503),
        ("57014", "query_timeout", 504),
        ("42501", "report_access_denied", 422),
        ("XX000", "gateway_unavailable", 503),
    ] {
        let ((code, body), ()) = tokio::join!(
            call(&router, "/api/database_overview", json!({})),
            refuse(&listener, state, "private-message")
        );
        assert_eq!(
            (code, body),
            (status, json!({"error": expected})),
            "{state}"
        );
        let ((code, response), ()) = tokio::join!(
            call(
                &router,
                "/mcp",
                json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":"report_resources","arguments":{"report":"Отчет.Тест"}}})
            ),
            refuse(&listener, state, "private-message")
        );
        assert_eq!(code, 200);
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_eq!(
            response["result"]["structuredContent"],
            json!({"error":expected})
        );
        assert!(!response.to_string().contains("private-"));
    }
    let ((code, body), ()) = tokio::join!(
        call(&router, "/api/list_objects", json!({})),
        refuse(
            &listener,
            "57014",
            "canceling statement due to user request"
        )
    );
    assert_eq!((code, body), (422, json!({"error":"cancelled"})));
}

#[tokio::test]
async fn probes_observe_trust_boundary_and_need_no_report_permissions() {
    for path in ["/health", "/ready"] {
        assert_eq!(
            request(path, Value::Null, Some(TOKEN), "elsewhere", false)
                .await
                .0,
            403
        );
        assert_eq!(
            request(path, Value::Null, Some(TOKEN), "localhost", true)
                .await
                .0,
            403
        );
        assert_eq!(post(path, json!({})).await.0, 405);
    }
    for token in [None, Some("bad")] {
        assert_eq!(
            request("/ready", Value::Null, token, "localhost", false)
                .await
                .0,
            401
        );
    }
    assert_eq!(
        request("/health", Value::Null, None, "localhost", false).await,
        (200, json!({"status":"ok"}))
    );
    assert_eq!(
        call(&service(), "/ready", Value::Null).await,
        (
            503,
            json!({"status":"not_ready","error":"gateway_unavailable"})
        )
    );
}

#[tokio::test]
async fn readiness_times_out_releases_slot_and_preserves_known_causes() {
    let (router, listener) = gateway_fixture().await;
    let service = router.clone();
    let pending = tokio::spawn(async move { call(&service, "/ready", Value::Null).await });
    let (_stalled, _) = tokio::time::timeout(std::time::Duration::from_secs(3), listener.accept())
        .await
        .expect("gateway connection")
        .unwrap();
    assert_eq!(
        call(&router, "/ready", Value::Null).await,
        (503, json!({"status":"not_ready","error":"busy"}))
    );
    assert_eq!(
        request_on(
            router.clone(),
            "/health",
            Value::Null,
            None,
            "localhost",
            false
        )
        .await,
        (200, json!({"status":"ok"}))
    );
    assert_eq!(
        pending.await.unwrap(),
        (503, json!({"status":"not_ready","error":"query_timeout"}))
    );
    for (state, expected) in [
        ("08006", "database_unavailable"),
        ("28P01", "authentication_failed"),
        ("53300", "connection_pool_exhausted"),
        ("42501", "gateway_unavailable"),
    ] {
        let (reply, ()) = tokio::join!(
            call(&router, "/ready", Value::Null),
            refuse(&listener, state, "private-message")
        );
        assert_eq!(reply, (503, json!({"status":"not_ready","error":expected})));
    }
}

// In the opt-in end-to-end harness, fail the first probe and forward the
// second to the live synthetic gateway while keeping the MCP router intact.
pub(super) async fn check_recovery() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut app = fixture();
    app.gateway = config::Settings::default().gateway("unf".into()).unwrap();
    assert_eq!(app.gateway.host, "127.0.0.1");
    assert!(app.gateway.insecure_loopback);
    let port = app.gateway.port;
    app.gateway.port = listener.local_addr().unwrap().port();
    let router = transport::router(Arc::new(app), vec!["localhost".to_owned()], TOKEN.into());
    let (down, ()) = tokio::join!(
        call(&router, "/ready", Value::Null),
        refuse(&listener, "08006", "provider offline")
    );
    assert_eq!(
        down,
        (
            503,
            json!({"status":"not_ready","error":"database_unavailable"})
        )
    );
    let relay = tokio::spawn(async move {
        let (mut probe, _) = listener.accept().await.unwrap();
        let mut server = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        tokio::io::copy_bidirectional(&mut probe, &mut server).await
    });
    let recovered = call(&router, "/ready", Value::Null).await;
    relay.abort();
    assert_eq!(recovered, (200, json!({"status":"ready"})));
}

#[tokio::test]
async fn prepared_text_cannot_reuse_gateway_authorization() {
    let (router, listener) = gateway_fixture().await;
    let (code, prepared) = call(
        &router,
        "/api/prepare_query",
        json!({"query":"SELECT * FROM Catalog.Items"}),
    )
    .await;
    assert_eq!(code, 200);
    for (state, expected) in [
        ("42501", "report_access_denied"),
        ("28P01", "authentication_failed"),
    ] {
        let ((_, body), ()) = tokio::join!(
            call(
                &router,
                "/api/explain_query",
                json!({"query":prepared["query_id"]})
            ),
            refuse(&listener, state, "sensitive message")
        );
        assert_eq!(body, json!({"error":expected}));
    }
}
