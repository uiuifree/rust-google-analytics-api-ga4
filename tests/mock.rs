//! Tests against a local mock server. They check the URL, method, headers and
//! body of every request and how the response is read, without calling Google.

use google_analytics_api_ga4::types::{
    Comparison, DateRange, Dimension, EmptyFilter, Filter, FilterExpression, Metric, Pivot,
};
use google_analytics_api_ga4::{
    AnalyticsDataApi, CheckCompatibilityRequest, Compatibility, GoogleApiError, MinuteRange,
    RunPivotReportRequest, RunRealtimeReportRequest, RunReportRequest,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

const PROPERTY: &str = "123456789";

/// What the mock server received.
#[derive(Debug)]
struct Received {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

impl Received {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    fn assert_post(&self, path: &str, body: Value) {
        assert_eq!(self.method, "POST");
        assert_eq!(self.path, path);
        assert_eq!(self.header("authorization"), Some("Bearer test-token"));
        assert_eq!(self.header("accept"), Some("application/json"));
        assert_eq!(self.header("content-type"), Some("application/json"));
        assert_eq!(serde_json::from_str::<Value>(&self.body).unwrap(), body);
    }
}

struct MockServer {
    url: String,
    received: JoinHandle<Received>,
}

impl MockServer {
    /// Answers one request with `status` and `body`.
    async fn start(status: u16, body: &str) -> MockServer {
        let response = format!(
            "HTTP/1.1 {status} Mock\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        Self::start_raw(response.into_bytes()).await
    }

    /// Answers one request with the given bytes as they are.
    async fn start_raw(response: Vec<u8>) -> MockServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let received = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let received = read_request(&mut socket).await;
            socket.write_all(&response).await.unwrap();
            socket.shutdown().await.unwrap();
            received
        });
        MockServer { url, received }
    }

    /// Client pointed at this server (with a trailing slash, which is dropped).
    fn api(&self) -> AnalyticsDataApi {
        AnalyticsDataApi::new().with_base_url(format!("{}/v1beta/", self.url))
    }

    async fn received(self) -> Received {
        self.received.await.unwrap()
    }
}

async fn read_request(socket: &mut TcpStream) -> Received {
    let mut buffer = Vec::new();
    let mut chunk = [0; 4096];
    let header_end = loop {
        let n = socket.read(&mut chunk).await.unwrap();
        assert_ne!(n, 0, "connection closed before the headers ended");
        buffer.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let head = String::from_utf8(buffer[..header_end].to_vec()).unwrap();
    let mut lines = head.split("\r\n");
    let mut request_line = lines.next().unwrap().split(' ');
    let method = request_line.next().unwrap().to_string();
    let path = request_line.next().unwrap().to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_string()))
        .collect();
    let length: usize = headers
        .get("content-length")
        .map_or(0, |value| value.parse().unwrap());
    while buffer.len() < header_end + length {
        let n = socket.read(&mut chunk).await.unwrap();
        assert_ne!(n, 0, "connection closed before the body ended");
        buffer.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8(buffer[header_end..header_end + length].to_vec()).unwrap();
    Received {
        method,
        path,
        headers,
        body,
    }
}

fn report_request() -> RunReportRequest {
    RunReportRequest {
        property: format!("properties/{PROPERTY}"),
        dimensions: Dimension::from_string_vec(vec!["date"]),
        metrics: Metric::from_string_vec(vec!["sessions"]),
        date_ranges: vec![DateRange::new("nov", "2026-11-01", "2026-11-30")],
        limit: Some("2".into()),
        offset: Some("4".into()),
        ..Default::default()
    }
}

fn report_request_json() -> Value {
    json!({
        "property": "properties/123456789",
        "dimensions": [{"name": "date"}],
        "metrics": [{"name": "sessions"}],
        "dateRanges": [{"name": "nov", "startDate": "2026-11-01", "endDate": "2026-11-30"}],
        "limit": "2",
        "offset": "4"
    })
}

// --- runReport ---

#[tokio::test]
async fn run_report_sends_post_and_reads_rows() {
    let server = MockServer::start(
        200,
        r#"{
            "dimensionHeaders": [{"name": "date"}],
            "metricHeaders": [{"name": "sessions", "type": "TYPE_INTEGER"}],
            "rows": [{"dimensionValues": [{"value": "20261101"}], "metricValues": [{"value": "42"}]}],
            "rowCount": 30,
            "metadata": {
                "currencyCode": "JPY",
                "timeZone": "Asia/Tokyo",
                "samplingMetadatas": [{"samplesReadCount": "1000", "samplingSpaceSize": "5000"}],
                "dataTruncationReasons": [{
                    "dataTruncationType": "DATA_TRUNCATION_TYPE_DATE_RANGE",
                    "dataTruncationMessage": "older data is cut",
                    "dataTruncationDateRanges": [{"startDate": "2026-11-01", "endDate": "2026-11-02"}]
                }]
            },
            "propertyQuota": {"tokensPerProjectPerHour": {"consumed": 3, "remaining": 1997}},
            "kind": "analyticsData#runReport"
        }"#,
    )
    .await;

    let response = server
        .api()
        .run_report("test-token", PROPERTY, &report_request())
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:runReport",
        report_request_json(),
    );
    let rows = response.rows.unwrap();
    assert_eq!(
        rows[0].metric_values.as_ref().unwrap()[0].value.as_deref(),
        Some("42")
    );
    assert_eq!(response.row_count, Some(30));
    let metadata = response.metadata.unwrap();
    let sampling = &metadata.sampling_metadatas.unwrap()[0];
    assert_eq!(sampling.samples_read_count.as_deref(), Some("1000"));
    assert_eq!(sampling.sampling_space_size.as_deref(), Some("5000"));
    let truncation = &metadata.data_truncation_reasons.unwrap()[0];
    assert_eq!(
        truncation.data_truncation_type.as_deref(),
        Some("DATA_TRUNCATION_TYPE_DATE_RANGE")
    );
    let range = &truncation.data_truncation_date_ranges.as_ref().unwrap()[0];
    assert_eq!(range.end_date.as_deref(), Some("2026-11-02"));
    let quota = response
        .property_quota
        .unwrap()
        .tokens_per_project_per_hour
        .unwrap();
    assert_eq!((quota.consumed, quota.remaining), (Some(3), Some(1997)));
}

#[tokio::test]
async fn run_report_raw_keeps_unknown_fields() {
    let body = r#"{"rows": [{"metricValues": [{"value": "1"}], "futureField": true}], "rowCount": 1, "somethingNew": {"a": 1}}"#;
    let server = MockServer::start(200, body).await;

    let response = server
        .api()
        .run_report_raw("test-token", PROPERTY, &report_request())
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:runReport",
        report_request_json(),
    );
    assert_eq!(response, serde_json::from_str::<Value>(body).unwrap());
}

#[tokio::test]
async fn run_report_sends_comparisons_and_empty_filter() {
    let server = MockServer::start(200, "{}").await;
    let request = RunReportRequest {
        comparisons: Some(vec![
            Comparison {
                comparison: Some("comparisons/1234".into()),
                ..Default::default()
            },
            Comparison {
                name: Some("no landing page".into()),
                dimension_filter: Some(FilterExpression {
                    filter: Some(Filter {
                        field_name: Some("landingPage".into()),
                        empty_filter: Some(EmptyFilter {}),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
        ]),
        ..report_request()
    };

    server
        .api()
        .run_report("test-token", PROPERTY, &request)
        .await
        .unwrap();

    let mut expected = report_request_json();
    expected["comparisons"] = json!([
        {"comparison": "comparisons/1234"},
        {"name": "no landing page", "dimensionFilter": {"filter": {"fieldName": "landingPage", "emptyFilter": {}}}}
    ]);
    server
        .received()
        .await
        .assert_post("/v1beta/properties/123456789:runReport", expected);
}

// --- the other methods ---

#[tokio::test]
async fn batch_run_reports_sends_the_requests() {
    let server = MockServer::start(
        200,
        r#"{"reports": [{"rowCount": 1}, {"rowCount": 2}], "kind": "analyticsData#batchRunReports"}"#,
    )
    .await;

    let response = server
        .api()
        .batch_run_reports(
            "test-token",
            PROPERTY,
            &[report_request(), report_request()],
        )
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:batchRunReports",
        json!({"requests": [report_request_json(), report_request_json()]}),
    );
    assert_eq!(response.reports.unwrap()[1].row_count, Some(2));
}

fn pivot_request() -> RunPivotReportRequest {
    RunPivotReportRequest {
        property: format!("properties/{PROPERTY}"),
        dimensions: Dimension::from_string_vec(vec!["country"]),
        metrics: Metric::from_string_vec(vec!["sessions"]),
        date_ranges: vec![DateRange::new("nov", "2026-11-01", "2026-11-30")],
        pivots: vec![Pivot {
            field_names: Some(vec!["country".into()]),
            limit: Some("5".into()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn pivot_request_json() -> Value {
    json!({
        "property": "properties/123456789",
        "dimensions": [{"name": "country"}],
        "metrics": [{"name": "sessions"}],
        "dateRanges": [{"name": "nov", "startDate": "2026-11-01", "endDate": "2026-11-30"}],
        "pivots": [{"fieldNames": ["country"], "limit": "5"}]
    })
}

#[tokio::test]
async fn run_pivot_report_sends_post() {
    let server = MockServer::start(
        200,
        r#"{"pivotHeaders": [{"rowCount": 7}], "kind": "analyticsData#runPivotReport"}"#,
    )
    .await;

    let response = server
        .api()
        .run_pivot_report("test-token", PROPERTY, &pivot_request())
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:runPivotReport",
        pivot_request_json(),
    );
    assert_eq!(response.pivot_headers.unwrap()[0].row_count, Some(7));
}

#[tokio::test]
async fn batch_run_pivot_reports_sends_the_requests() {
    let server = MockServer::start(200, r#"{"pivotReports": [{}]}"#).await;

    let response = server
        .api()
        .batch_run_pivot_reports("test-token", PROPERTY, &[pivot_request()])
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:batchRunPivotReports",
        json!({"requests": [pivot_request_json()]}),
    );
    assert_eq!(response.pivot_reports.unwrap().len(), 1);
}

#[tokio::test]
async fn run_realtime_report_sends_post() {
    let server = MockServer::start(
        200,
        r#"{"rows": [{"metricValues": [{"value": "5"}]}], "rowCount": 1}"#,
    )
    .await;
    let request = RunRealtimeReportRequest {
        metrics: Metric::from_string_vec(vec!["activeUsers"]),
        minute_ranges: Some(vec![MinuteRange::new("last 5", 4, 0)]),
        ..Default::default()
    };

    let response = server
        .api()
        .run_realtime_report("test-token", PROPERTY, &request)
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:runRealtimeReport",
        json!({
            "dimensions": [],
            "metrics": [{"name": "activeUsers"}],
            "minuteRanges": [{"name": "last 5", "startMinutesAgo": 4, "endMinutesAgo": 0}]
        }),
    );
    assert_eq!(response.row_count, Some(1));
}

#[tokio::test]
async fn check_compatibility_sends_post() {
    let server = MockServer::start(
        200,
        r#"{"dimensionCompatibilities": [{"dimensionMetadata": {"apiName": "country"}, "compatibility": "COMPATIBLE"}]}"#,
    )
    .await;
    let request = CheckCompatibilityRequest {
        dimensions: Some(Dimension::from_string_vec(vec!["country"])),
        compatibility_filter: Some(Compatibility::Compatible),
        ..Default::default()
    };

    let response = server
        .api()
        .check_compatibility("test-token", PROPERTY, &request)
        .await
        .unwrap();

    server.received().await.assert_post(
        "/v1beta/properties/123456789:checkCompatibility",
        json!({"dimensions": [{"name": "country"}], "compatibilityFilter": "COMPATIBLE"}),
    );
    let compatibility = &response.dimension_compatibilities.unwrap()[0];
    assert_eq!(compatibility.compatibility, Some(Compatibility::Compatible));
}

#[tokio::test]
async fn get_metadata_sends_get_without_body() {
    let server = MockServer::start(
        200,
        r#"{
            "name": "properties/123456789/metadata",
            "dimensions": [{"apiName": "date"}],
            "metrics": [{"apiName": "sessions", "type": "TYPE_INTEGER"}],
            "comparisons": [{"apiName": "comparisons/1234", "uiName": "Mobile", "description": "mobile traffic"}]
        }"#,
    )
    .await;

    let response = server
        .api()
        .get_metadata("test-token", PROPERTY)
        .await
        .unwrap();

    let received = server.received().await;
    assert_eq!(received.method, "GET");
    assert_eq!(received.path, "/v1beta/properties/123456789/metadata");
    assert_eq!(received.header("authorization"), Some("Bearer test-token"));
    assert_eq!(received.body, "");
    assert_eq!(received.header("content-type"), None);
    let comparison = &response.comparisons.unwrap()[0];
    assert_eq!(comparison.api_name.as_deref(), Some("comparisons/1234"));
    assert_eq!(comparison.ui_name.as_deref(), Some("Mobile"));
    assert_eq!(comparison.description.as_deref(), Some("mobile traffic"));
}

// --- Errors ---

#[tokio::test]
async fn error_status_is_reported_with_body() {
    let body = r#"{"error": {"code": 403, "message": "denied"}}"#;
    let server = MockServer::start(403, body).await;

    let error = server
        .api()
        .run_report_raw("test-token", PROPERTY, &report_request())
        .await
        .unwrap_err();

    assert!(
        matches!(&error, GoogleApiError::Response(403, message) if message == body),
        "{error}"
    );
}

#[tokio::test]
async fn non_json_body_is_reported() {
    let server = MockServer::start(200, "not json").await;

    let error = server
        .api()
        .get_metadata("test-token", PROPERTY)
        .await
        .unwrap_err();

    assert!(
        matches!(&error, GoogleApiError::JsonParse(body) if body == "not json"),
        "{error}"
    );
}

#[tokio::test]
async fn refused_connection_is_reported_without_the_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let api = AnalyticsDataApi::new().with_base_url(format!("http://127.0.0.1:{port}"));
    let error = api
        .run_report("SECRET-TOKEN", PROPERTY, &report_request())
        .await
        .unwrap_err();

    assert!(matches!(error, GoogleApiError::Connection(_)), "{error}");
    assert!(!format!("{error}").contains("SECRET-TOKEN"));
}

#[tokio::test]
async fn cut_off_body_is_reported() {
    let server = MockServer::start_raw(
        b"HTTP/1.1 200 OK\r\ncontent-length: 100\r\nconnection: close\r\n\r\n{".to_vec(),
    )
    .await;

    let error = server
        .api()
        .get_metadata("test-token", PROPERTY)
        .await
        .unwrap_err();

    assert!(matches!(error, GoogleApiError::Connection(_)), "{error}");
}

// --- Client settings ---

#[tokio::test]
async fn with_client_uses_the_given_client() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    // Accepts the connection but never answers
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        tokio::time::sleep(Duration::from_secs(5)).await;
        drop(socket);
    });

    let client = google_analytics_api_ga4::reqwest::Client::builder()
        .timeout(Duration::from_millis(100))
        .build()
        .unwrap();
    let api = AnalyticsDataApi::new()
        .with_client(client)
        .with_base_url(url);
    let started = Instant::now();
    let error = api.get_metadata("test-token", PROPERTY).await.unwrap_err();

    // The client's 100 ms timeout fired, not the 120 s default
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(matches!(error, GoogleApiError::Connection(_)), "{error}");
    server.abort();
}

#[test]
fn default_points_at_google() {
    let debug = format!("{:?}", AnalyticsDataApi::default());
    assert!(
        debug.contains("\"https://analyticsdata.googleapis.com/v1beta\""),
        "{debug}"
    );
    assert!(debug.contains("timeout: Some(120s)"), "{debug}");
}
