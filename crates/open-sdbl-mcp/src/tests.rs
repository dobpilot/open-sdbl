use super::*;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use tower::ServiceExt;

mod availability;

const TOKEN: &str = "test-credential-only-for-local-requests";
pub(crate) fn fixture() -> App {
    App::new(GatewayConfig {
        host: "127.0.0.1".into(),
        port: 1,
        user: "test".into(),
        database: "fixture".into(),
        password: String::new().into(),
        ca_file: None,
        insecure_loopback: true,
    })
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
    request_on(service(), path, body, token, host, origin).await
}
async fn request_on(
    router: Router,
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
    let resp = router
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
async fn dispatch_limit_is_shared_by_transports_in_one_instance() {
    let app = Arc::new(fixture());
    let router = transport::router(app.clone(), vec!["localhost".to_owned()], TOKEN.into());
    let _busy = app.workers.try_acquire_many(4).unwrap();
    let args = json!({"query":"SELECT 1"});
    let path = "/api/inspect_query";
    let blocked = request_on(
        router.clone(),
        path,
        args.clone(),
        Some(TOKEN),
        "localhost",
        false,
    )
    .await;
    assert_eq!(blocked, (429, json!({"error":"busy"})));
    let (_, native) = request_on(
        router,
        "/mcp",
        json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"inspect_query","arguments":args}
        }),
        Some(TOKEN),
        "localhost",
        false,
    )
    .await;
    assert_eq!(native["result"]["structuredContent"]["error"], "busy");
    assert_eq!(post(path, args).await.0, 200);
}

#[tokio::test]
async fn reject_before_tool_execution() {
    for path in [
        "/mcp",
        "/api/database_overview",
        "/api/analyze_partitioning",
    ] {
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
    assert_eq!(tools.len(), 13);
    assert!(
        tools
            .iter()
            .any(|tool| tool["name"] == "analyze_partitioning")
    );
    assert_eq!(schema["paths"].as_object().unwrap().len(), tools.len());
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let operation = &schema["paths"][format!("/api/{name}")]["post"];
        assert_eq!(operation["operationId"], name);
        let read = !matches!(name, "prepare_query" | "validate_optimization");
        assert_eq!(operation["x-readOnlyHint"], read);
        assert_eq!(tool["annotations"]["readOnlyHint"], read);
        for (status, kind) in [
            ("429", "Busy"),
            ("503", "DependencyUnavailable"),
            ("504", "Timeout"),
        ] {
            let path = operation["responses"][status]["$ref"].as_str().unwrap();
            assert_eq!(path, format!("#/components/responses/{kind}"));
            let response = schema.pointer(path.strip_prefix('#').unwrap()).unwrap();
            let codes =
                &response["content"]["application/json"]["schema"]["properties"]["error"]["enum"];
            for code in codes.as_array().unwrap() {
                let error = Failure::new(code.as_str().unwrap());
                assert_eq!(error.status().as_str(), status);
            }
        }
        let input = &tool["inputSchema"];
        let http = &operation["requestBody"]["content"]["application/json"]["schema"];
        assert_eq!(http["properties"], input["properties"], "{name}");
        assert_eq!(http["required"], input["required"], "{name}");
        if matches!(
            name,
            "explain_query" | "validate_optimization" | "analyze_partitioning"
        ) {
            let fields = &input["properties"];
            let value = &fields["parameters"]["items"]["properties"]["value"];
            let list = value["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["properties"]["type"]["const"] == "list")
                .unwrap();
            let items = &list["properties"]["items"];
            assert_eq!(items["maxItems"], 100);
            assert_eq!(items["minItems"], 1);
            let kinds = items["items"]["oneOf"].as_array().unwrap();
            assert!(
                kinds
                    .iter()
                    .all(|s| s["properties"]["type"]["const"] != "list"
                        && s["properties"]["type"]["const"] != "null")
            );
            assert_eq!(
                kinds
                    .iter()
                    .filter(|s| s["properties"]["type"]["const"] == "date")
                    .count(),
                2
            );
            let dates: Vec<_> = value["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| s["properties"]["type"]["const"] == "date")
                .collect();
            assert_eq!(dates.len(), 2);
            assert!(dates.iter().all(|s| s["additionalProperties"] == false));
            assert!(
                dates
                    .iter()
                    .any(|s| s["required"] == json!(["type", "year", "month", "day"]))
            );
            assert!(
                dates
                    .iter()
                    .any(|s| s["required"] == json!(["type", "value"])
                        && s["properties"]["value"]["pattern"].is_string())
            );
            let check_references = |variants: &[Value]| {
                for field in ["uuid", "hex"] {
                    let shape = variants
                        .iter()
                        .find(|v| {
                            v["properties"]["type"]["const"] == "reference"
                                && v["required"] == json!(["type", "object", field])
                        })
                        .unwrap();
                    assert_eq!(shape["additionalProperties"], false);
                    assert!(shape["properties"][field]["pattern"].is_string());
                    assert!(shape["properties"][field]["examples"][0].is_string());
                }
            };
            check_references(value["oneOf"].as_array().unwrap());
            check_references(kinds);
            if name == "analyze_partitioning" {
                let samples = fields["key_samples"]["items"]["oneOf"].as_array().unwrap();
                check_references(samples);
                assert!(
                    samples
                        .iter()
                        .all(|s| s["properties"]["type"]["const"] != "list")
                );
            }
        }
        if let Some(fields) = input["properties"].as_object() {
            for (field, spec) in fields {
                assert!(spec["type"].is_string(), "{name}.{field}: {spec}");
            }
        }
        let (max, required) = match name {
            "list_objects" => (100, Value::Null),
            "describe_object" | "list_enum_values" => (100, json!(["name"])),
            "report_resources" => (100, json!(["report"])),
            "report_source" | "report_datasets" => {
                assert_eq!(input["properties"]["path"]["type"], "string");
                (32768, json!(["report"]))
            }
            _ => continue,
        };
        assert_eq!(input["required"], required, "{name}");
        let limit = &input["properties"]["limit"];
        assert_eq!(limit["type"], "integer");
        assert_eq!(limit["minimum"], 1);
        assert_eq!(limit["maximum"], max);
    }
}

#[tokio::test]
async fn explain_query_rejects_missing_query_wrapped_body_and_invalid_date() {
    for payload in [
        json!({}),
        json!({"body":{"query":"ВЫБРАТЬ 1 КАК Число"}}),
        json!({"query":null}),
        json!({"query":"ВЫБРАТЬ &КонецПериода КАК Граница","parameters":[
            {"name":"КонецПериода","value":{"type":"date","value":"2026-11-02T00:00:00Z"}}
        ]}),
    ] {
        assert_eq!(
            post("/api/explain_query", payload).await,
            (400, json!({"error":"invalid_input"}))
        );
    }
}

#[tokio::test]
async fn malformed_references_have_safe_diagnostics_before_gateway_access() {
    let bad_hex = json!({"type":"reference","object":"Secret.Target","hex":"00112233-4455-6677-8899-aabbccddeeff"});
    let bad_uuid = json!({"type":"reference","object":"Secret.Target","uuid":"8899aabbccddeeff6677445500112233"});
    let params = |value: Value| json!([{"name":"Организация","value":value}]);
    for (tool, args) in [
        (
            "explain_query",
            json!({"query":"SELECT &Организация","parameters":params(bad_hex.clone())}),
        ),
        (
            "validate_optimization",
            json!({"original":"x","candidate":"y",
            "parameters":params(json!({"type":"list","items":[bad_uuid]}))}),
        ),
        (
            "analyze_partitioning",
            json!({"query":"x","start_parameter":"С","end_parameter":"До",
            "start_date":"2026-11-01","end_exclusive":"2026-12-01","inclusive_end":false,
            "key_parameter":"Организация","key_enabled_parameter":"Вкл","key_samples":[bad_hex]}),
        ),
    ] {
        let (status, error) = post(&format!("/api/{tool}"), args.clone()).await;
        assert_eq!(status, 422, "{error}");
        assert_eq!(error["error"], "invalid_parameter");
        assert_eq!(error["parameter"], "Организация");
        assert_eq!(error["reason"], "invalid_reference_format");
        assert!(error["expected"].as_str().unwrap().contains("RRRef"));
        let (_, mcp) = post(
            "/mcp",
            json!({"jsonrpc":"2.0","id":9,"method":"tools/call",
            "params":{"name":tool,"arguments":args}}),
        )
        .await;
        assert_eq!(mcp["result"]["structuredContent"], error);
        for secret in ["Secret.Target", "00112233", "8899aabb"] {
            assert!(!mcp.to_string().contains(secret));
        }
    }
    let (_, error) = post(
        "/api/explain_query",
        json!({"query":"x",
        "parameters":[{"name":"unsafe\nname","value":bad_uuid}]}),
    )
    .await;
    assert!(error.get("parameter").is_none());
}

#[tokio::test]
async fn unavailable_gateway_and_unsafe_input() {
    let (status, error) = post(
        "/api/analyze_partitioning",
        json!({"query":"ВЫБРАТЬ &С, &До","start_parameter":"С","end_parameter":"До",
            "start_date":"2026-04-01","end_exclusive":"2026-05-01",
            "inclusive_end":false,"window_days":[1,2,3]}),
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(error["error"], "partition_plan_limit");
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
        assert_eq!(status, 503);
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
        assert_eq!(status, 503);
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
    availability::check_recovery().await;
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
    // A missing configuration report must not look like a gateway outage.
    let (status, error) = request_on(
        router.clone(),
        "/api/report_resources",
        json!({"report":"Отчет.Продажи"}),
        Some(TOKEN),
        "localhost",
        false,
    )
    .await;
    assert_eq!(status, 422);
    assert_eq!(error, json!({"error":"report_or_resource_unavailable"}));
    let batch = json!({"query":"ВЫБРАТЬ &Дата КАК Период, 1 КАК Номер ПОМЕСТИТЬ ВТ; ВЫБРАТЬ ВТ.Номер ИЗ ВТ ГДЕ ВТ.Период МЕЖДУ &С И &До И ВТ.Номер В (&Список)"});
    let reference = call("/api/prepare_query", batch.clone()).await;
    assert_eq!(
        call("/api/inspect_query", batch).await["statements"][1]["dependencies"],
        json!([0])
    );
    let batch_args = json!({"query":reference["query_id"],"start_date":"2026-11-01","end_exclusive":"2026-12-01",
        "start_parameter":"С","end_parameter":"До","inclusive_end":true,"window_days":[1,7],
        "parameters":[{"name":"Дата","value":{"type":"date","value":"2026-11-15"}},{"name":"Список","value":{"type":"list","items":[{"type":"number","unscaled":1},{"type":"number","unscaled":2}]}}]});
    let batch_plans = call("/api/analyze_partitioning", batch_args).await;
    assert_eq!(batch_plans["plan_count"], 36);
    let overview = call("/api/database_overview", json!({})).await;
    assert_eq!(overview["provider"], "postgres");
    assert_eq!(overview["compare_enabled"], false);
    let partition_args = json!({
        "query":r#"ВЫБРАТЬ Д.Период КАК Дата ИЗ
            (ВЫБРАТЬ &Дата КАК Период, "A" КАК Категория) КАК Д
            ГДЕ Д.Период >= &С И Д.Период < &До
            И Д.Категория В (&Виды) И (НЕ &ИспользоватьКлюч ИЛИ Д.Категория = &Категория)"#,
        "start_parameter":"С","end_parameter":"До","inclusive_end":false,
        "start_date":"2026-04-01","end_exclusive":"2026-05-01",
        "parameters":[{"name":"Дата","value":{"type":"date","value":"2026-04-07"}},{"name":"Виды","value":{"type":"list","items":[{"type":"string","value":"A"},{"type":"string","value":"B"}]}}],
        "window_days":[7],
        "key_parameter":"Категория","key_enabled_parameter":"ИспользоватьКлюч",
        "key_samples":[{"type":"string","value":"sample-not-for-output"},{"type":"string","value":"A"}]
    });
    let http = call("/api/analyze_partitioning", partition_args.clone()).await;
    let prepared = call(
        "/api/prepare_query",
        json!({"query":partition_args["query"]}),
    )
    .await;
    let mut by_ref = partition_args.clone();
    by_ref["query"] = prepared["query_id"].clone();
    assert_eq!(call("/api/analyze_partitioning", by_ref).await, http);
    let native = call(
        "/mcp",
        json!({"jsonrpc":"2.0","id":11,"method":"tools/call",
        "params":{"name":"analyze_partitioning","arguments":partition_args}}),
    )
    .await;
    assert_eq!(native["result"]["structuredContent"], http);
    assert_eq!(http["plan_count"], 8, "{http}");
    assert!(!http["baseline"]["filters"].as_array().unwrap().is_empty());
    assert_eq!(http["strategies"][1]["kind"], "key_samples");
    assert_eq!(http["strategies"][1]["partitions"][1]["sample_index"], 1);
    assert!(!http.to_string().contains("sample-not-for-output"));
    assert_eq!(http["strategies"][0]["partitions"][4]["start_day"], 28);
    assert_eq!(
        http["strategies"][0]["partitions"][4]["end_day_exclusive"],
        30
    );
    assert_eq!(http["equivalence"], "unverified");
    assert!(!http.to_string().contains("2026-04-01"));
    assert!(!http.to_string().contains("ВЫБРАТЬ"));
    let list = call("/api/list_objects", json!({"search":"ВариантыОтчетов"})).await;
    let name = "Справочник.ВариантыОтчетов";
    let canonical =
        json!({"type":"reference","object":name,"uuid":"00112233-4455-6677-8899-aabbccddeeff"});
    let physical =
        json!({"type":"reference","object":name,"hex":"8899aabbccddeeff6677445500112233"});
    let filter = "ВЫБРАТЬ Т.Ссылка ИЗ Справочник.ВариантыОтчетов Т ГДЕ Т.Ссылка = &Вариант";
    let params = |value: &Value| json!([{"name":"Вариант","value":value}]);
    let canonical_plan = call(
        "/api/explain_query",
        json!({"query":filter,"parameters":params(&canonical)}),
    )
    .await;
    assert_eq!(
        canonical_plan,
        call(
            "/api/explain_query",
            json!({"query":filter,"parameters":params(&physical)})
        )
        .await
    );
    let validation = call(
        "/api/validate_optimization",
        json!({"original":filter,"candidate":filter,"parameters":params(&canonical)}),
    )
    .await;
    assert_eq!(validation["columns_match"], true);
    let probes = call("/api/analyze_partitioning",json!({
        "query":"ВЫБРАТЬ Т.День ИЗ (ВЫБРАТЬ &С КАК День, ЗНАЧЕНИЕ(Справочник.ВариантыОтчетов.ПустаяСсылка) КАК Ключ) Т ГДЕ Т.День < &До И (НЕ &Вкл ИЛИ Т.Ключ = &Вариант)",
        "start_parameter":"С","end_parameter":"До","start_date":"2026-11-01","end_exclusive":"2026-11-02",
        "inclusive_end":false,"key_parameter":"Вариант","key_enabled_parameter":"Вкл",
        "key_samples":[canonical,physical]
    })).await;
    assert_eq!(probes["plan_count"], 4);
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
    let query =
        "ВЫБРАТЬ НАЧАЛОПЕРИОДА(&НачалоПериода, ДЕНЬ) КАК ДатаДня, &КонецПериода КАК Граница";
    // Pad before the SELECT so truncation cannot silently return the same plan.
    let long = format!(
        "//{}\n{query}",
        "я".repeat(3156 - query.chars().count() - 3)
    );
    let iso_parameters = json!([
        {"name":"НачалоПериода","value":{"type":"date","value":"2026-11-01"}},
        {"name":"КонецПериода","value":{"type":"date","value":"2026-11-02T00:00:00"}}
    ]);
    let prepared = call("/api/prepare_query", json!({"query":long})).await;
    let id = prepared["query_id"].as_str().unwrap();
    let mixed = call(
        "/api/validate_optimization",
        json!({"original":id,"candidate":query,"parameters":iso_parameters}),
    )
    .await;
    assert_eq!(mixed["columns_match"], true);
    for text in [query, long.as_str(), id] {
        let args = json!({"query":text,"parameters":[
            {"name":"НачалоПериода","value":{"type":"date","year":2026,"month":11,"day":1}},
            {"name":"КонецПериода","value":{"type":"date","year":2026,"month":11,"day":2}}
        ],"native_plan":true});
        let plan = call("/api/explain_query", args).await;
        assert_eq!(plan["columns"][0]["label"], "ДатаДня");
        assert_eq!(plan["columns"][1]["label"], "Граница");
        let args = json!({"query":text,"parameters":iso_parameters,"native_plan":true});
        assert_eq!(call("/api/explain_query", args.clone()).await, plan);
        let native = call(
            "/mcp",
            json!({"jsonrpc":"2.0","id":12,"method":"tools/call",
                "params":{"name":"explain_query","arguments":args}}),
        )
        .await;
        assert_eq!(native["result"]["structuredContent"], plan);
    }
    let result = call(
        "/api/validate_optimization",
        json!({"original":query,"candidate":query,"parameters":iso_parameters}),
    )
    .await;
    assert_eq!(result["columns_match"], true);
    assert_eq!(result["comparison"]["status"], "not_requested");
    let query = "ВЫБРАТЬ 1 КАК Число";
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
        let http = call(
            "/api/report_datasets",
            json!({"report":target,"path":"Макеты.Schema","limit":null}),
        )
        .await;
        assert_eq!(&http, dataset);
    }
    let builtin = std::env::var("MCP_TEST_BUILTIN").unwrap();
    let result = call("/api/report_datasets", json!({"report":builtin})).await;
    assert_eq!(result["path"], "Отчет.ЗамерОтчета.Макеты.ВыбраннаяСхема");
    assert_eq!(result["dataset_count"], 0);
    let explicit_nulls = call(
        "/api/report_datasets",
        json!({"report":builtin,"path":null,"limit":null}),
    )
    .await;
    assert_eq!(result, explicit_nulls);
}

#[tokio::test]
async fn inspection_is_local_and_literal_free() {
    let args = json!({"query":"SELECT -SUM(M.Qty) AS Q FROM Movements AS M WHERE M.Label = \"private\" AND M.Kind IN (&Kinds)","parameter_names":["unused"]});
    let (code, http) = post("/api/inspect_query", args.clone()).await;
    assert_eq!(code, 200);
    assert_eq!(http["missing"], json!(["Kinds"]));
    assert_eq!(http["unused"], json!(["unused"]));
    assert_eq!(
        http["statements"][0]["branches"][0]["clauses"][0]["sign"],
        -1
    );
    assert!(!http.to_string().contains("private"));
    let (_,mcp)=post("/mcp",json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"inspect_query","arguments":args}})).await;
    assert_eq!(mcp["result"]["structuredContent"], http);
    assert_eq!(
        post("/api/inspect_query", json!({"query":"{bad"})).await.0,
        422
    );
    assert_eq!(
        request("/api/inspect_query", json!({}), None, "localhost", false)
            .await
            .0,
        401
    );
}

#[test]
fn aggregate_list_budget() {
    let mut p: Vec<Parameter> = (0..11)
        .map(|i| Parameter {
            name: format!("p{i}"),
            value: Input::List {
                items: vec![Scalar::Boolean { value: true }; 100],
            },
        })
        .collect();
    assert!(!valid_lists(&p));
    p.pop();
    assert!(valid_lists(&p));
}

#[tokio::test]
async fn prepared_across_transports() {
    let router = service();
    let query = format!("// {}\nSELECT &Key AS X", "ю".repeat(3000));
    let (status, result) = request_on(
        router.clone(),
        "/api/prepare_query",
        json!({"query":query}),
        Some(TOKEN),
        "localhost",
        false,
    )
    .await;
    assert_eq!(status, 200);
    let id = &result["query_id"];
    assert_eq!(result["expires_in_seconds"], 900);
    assert!(!result.to_string().contains("SELECT"));
    let (_,mcp)=request_on(router.clone(),"/mcp",json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"inspect_query","arguments":{"query":id}}}),Some(TOKEN),"localhost",false).await;
    let (_, inline) = post("/api/inspect_query", json!({"query":query})).await;
    assert_eq!(mcp["result"]["structuredContent"], inline);
    assert_eq!(
        request_on(
            router,
            "/api/inspect_query",
            json!({"query":id}),
            None,
            "localhost",
            false
        )
        .await
        .0,
        401
    );
    for (path, body) in [
        ("/api/explain_query", json!({"query":id})),
        ("/api/inspect_query", json!({"query":id})),
        (
            "/api/validate_optimization",
            json!({"original":"SELECT 1","candidate":id}),
        ),
        (
            "/api/analyze_partitioning",
            json!({"query":id,"start_date":"2026-11-01","end_exclusive":"2026-11-02","start_parameter":"a","end_parameter":"b","inclusive_end":false}),
        ),
    ] {
        assert_eq!(
            post(path, body).await,
            (422, json!({"error":"query_unavailable"}))
        );
    }
}
