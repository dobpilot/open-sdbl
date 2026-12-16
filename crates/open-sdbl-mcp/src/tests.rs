use super::*;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use tower::ServiceExt;

const TOKEN: &str = "test-credential-only-for-local-requests";
pub(crate) fn fixture() -> App {
    App {
        gateway: GatewayConfig {
            host: "127.0.0.1".into(),
            port: 1,
            user: "test".into(),
            database: "fixture".into(),
            password: String::new().into(),
            ca_file: None,
            insecure_loopback: true,
        },
    }
}

fn service() -> Router {
    transport::router(
        Arc::new(fixture()),
        vec!["localhost".to_owned()],
        TOKEN.into(),
    )
}
async fn request(
    path: &str,
    body: Value,
    token: Option<&str>,
    host: &str,
    origin: bool,
) -> (u16, Value) {
    let mut req = Request::builder()
        .method(if body.is_null() { "GET" } else { "POST" })
        .uri(path)
        .header("Host", host)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-11-25");
    if let Some(token) = token {
        req = req.header("Authorization", format!("Bearer {token}"));
    }
    if origin {
        req = req.header("Origin", "https://example.com");
    }
    let resp = service()
        .oneshot(req.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status().as_u16();
    let data = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&data).unwrap_or_default())
}
async fn post(path: &str, body: Value) -> (u16, Value) {
    request(path, body, Some(TOKEN), "localhost", false).await
}

#[tokio::test]
async fn reject_before_tool_execution() {
    for path in ["/mcp", "/api/database_overview"] {
        for token in [None, Some("incorrect")] {
            assert_eq!(
                request(path, json!({}), token, "localhost", false).await.0,
                401
            );
        }
        assert_eq!(
            request(path, json!({}), Some(TOKEN), "evil.example", false)
                .await
                .0,
            403
        );
        assert_eq!(
            request(path, json!({}), Some(TOKEN), "localhost", true)
                .await
                .0,
            403
        );
    }
}

#[tokio::test]
async fn schema_aliases_are_public_and_match_the_cli_export() {
    let router = service();
    for path in [
        "/openapi.json",
        "/api/openapi.json",
        "/swagger.json",
        "/api/swagger.json",
    ] {
        let req = Request::get(path)
            .header("Host", "localhost")
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), 200, "{path}");
        assert_eq!(response.headers()["content-type"], "application/json");
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(
            body.as_ref(),
            include_bytes!("../openapi.json").as_slice(),
            "{path}"
        );
        assert_eq!(
            request(path, Value::Null, None, "evil.example", false)
                .await
                .0,
            403
        );
        assert_eq!(
            request(path, Value::Null, None, "localhost", true).await.0,
            403
        );
    }
}

#[tokio::test]
async fn discovery_and_schema_match() {
    let (status,init)=post("/mcp",json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"tester","version":"1"}}})).await;
    assert_eq!(status, 200);
    assert_eq!(init["result"]["serverInfo"]["name"], "open-sdbl-mcp");
    let (status, discovery) = post(
        "/mcp",
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}),
    )
    .await;
    assert_eq!(status, 200);
    let tools = discovery["result"]["tools"].as_array().unwrap();
    let (status, schema) = request("/openapi.json", Value::Null, None, "localhost", false).await;
    assert_eq!(status, 200);
    assert!(!schema.to_string().contains(TOKEN));
    assert_eq!(
        schema,
        serde_json::from_str::<Value>(include_str!("../openapi.json")).unwrap()
    );
    assert_eq!(schema["security"], json!([{"bearerAuth":[]}]));
    assert_eq!(tools.len(), 9);
    assert_eq!(schema["paths"].as_object().unwrap().len(), tools.len());
    for tool in tools {
        let path = format!("/api/{}", tool["name"].as_str().unwrap());
        assert_eq!(schema["paths"][path]["post"]["operationId"], tool["name"]);
    }
}

#[tokio::test]
async fn unavailable_gateway_and_unsafe_input() {
    for (tool, body) in [
        ("database_overview", json!({})),
        ("list_objects", json!({})),
        ("describe_object", json!({"name":"test"})),
        ("relation_statistics", json!({"names":["test"]})),
        ("explain_query", json!({"query":"secret-value"})),
        (
            "validate_optimization",
            json!({"original":"a","candidate":"b","compare_rows":true}),
        ),
    ] {
        let (status, response) = post(&format!("/api/{tool}"), body).await;
        assert_eq!(status, 422);
        assert_eq!(response, json!({"error":"gateway_unavailable"}));
    }
    assert_eq!(
        post("/api/explain_query", json!({"query":"x","analyze":true}))
            .await
            .0,
        400
    );
}

#[tokio::test]
async fn report_tools_never_fall_back_to_the_database_login() {
    let args = json!({"report":"Отчет.ЗамерОтчета"});
    for tool in ["report_resources", "report_source", "report_datasets"] {
        let (status, response) = post(&format!("/api/{tool}"), args.clone()).await;
        assert_eq!(status, 422);
        assert_eq!(response["error"], "gateway_unavailable");
    }
    let (status, _) = post(
        "/api/report_source",
        json!({"report":"Отчет.Тест","host":"other"}),
    )
    .await;
    assert_eq!(status, 400);
}

#[tokio::test]
#[ignore = "run via the pgwire mcp_report_roundtrip test"]
async fn gateway_fixture_client() {
    let mut app = fixture();
    app.gateway = config::Settings::default().gateway("unf".into()).unwrap();
    let router = transport::router(Arc::new(app), vec!["localhost".to_owned()], TOKEN.into());
    let call = |path: &str, args: Value| {
        let request = Request::post(path)
            .header("Host", "localhost")
            .header("Authorization", format!("Bearer {TOKEN}"))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-11-25")
            .body(Body::from(args.to_string()))
            .unwrap();
        let response = router.clone().oneshot(request);
        async move {
            let response = response.await.unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            let value: Value = serde_json::from_slice(&body).unwrap();
            assert!(status.is_success(), "{value}");
            value
        }
    };
    let overview = call("/api/database_overview", json!({})).await;
    assert_eq!(overview["provider"], "postgres");
    assert_eq!(overview["compare_enabled"], false);
    let list = call("/api/list_objects", json!({"search":"ВариантыОтчетов"})).await;
    let name = "Справочник.ВариантыОтчетов";
    assert_eq!(list["objects"][0], name, "{list}");
    let details = call("/api/describe_object", json!({"name":name,"limit":1})).await;
    assert_eq!(details["attributes"].as_array().unwrap().len(), 1);
    let links = details["dependencies"].as_array().unwrap();
    for name in [
        "Справочник.ДополнительныеОтчетыИОбработки",
        "Справочник.ИдентификаторыОбъектовМетаданных",
    ] {
        assert!(links.contains(&json!(name)), "{links:?}");
    }

    let stats = call(
        "/api/relation_statistics",
        json!({"names":[name,"unresolved"]}),
    )
    .await;
    assert_eq!(stats["relations"][1]["available"], false);
    let query = "ВЫБРАТЬ 1 КАК Число";
    let plan = call(
        "/api/explain_query",
        json!({"query":query,"native_plan":true}),
    )
    .await;
    assert_eq!(plan["columns"][0]["label"], "Число");
    let result = call(
        "/api/validate_optimization",
        json!({"original":query,"candidate":query}),
    )
    .await;
    assert_eq!(result["columns_match"], true);
    assert_eq!(result["comparison"]["status"], "not_requested");
    let denied=call("/mcp",json!({"jsonrpc":"2.0","id":4,"method":"tools/call",
"params":{"name":"validate_optimization","arguments":{"original":query,"candidate":query,"compare_rows":true}}})).await;
    assert_eq!(
        denied["result"]["structuredContent"]["error"], "comparison_disabled",
        "{denied}"
    );
    for (variable, root) in [
        ("MCP_TEST_VARIANT", "ВнешнийОтчет.ExternalProbe"),
        ("MCP_TEST_PROCESSOR", "ВнешняяОбработка.ExternalProbe"),
    ] {
        let target = std::env::var(variable).unwrap();
        let resources = call("/api/report_resources", json!({"report":target})).await;
        assert_eq!(resources["root"], root);
        let source = call("/api/report_source", json!({"report":target})).await;
        assert!(source["text"].as_str().unwrap().contains("Возврат 1;"));
        let xml = call(
            "/api/report_source",
            json!({"report":target,"path":"Макеты.Schema"}),
        )
        .await;
        assert!(
            xml["text"]
                .as_str()
                .unwrap()
                .contains("dataCompositionSchema")
        );
        let response=call("/mcp",json!({"jsonrpc":"2.0","id":9,"method":"tools/call",
            "params":{"name":"report_datasets","arguments":{"report":target,"path":"Макеты.Schema"}}})).await;
        let dataset = &response["result"]["structuredContent"];
        assert_eq!(dataset["dataset_count"], 1);
        assert_eq!(dataset["query"], "ВЫБРАТЬ 1 КАК Значение");
    }
    let builtin = std::env::var("MCP_TEST_BUILTIN").unwrap();
    let result = call("/api/report_datasets", json!({"report":builtin})).await;
    assert_eq!(result["path"], "Отчет.ЗамерОтчета.Макеты.ВыбраннаяСхема");
    assert_eq!(result["dataset_count"], 0);
}
