#![doc = include_str!("../README.md")]

mod batch_run_pivot_reports;
mod batch_run_reports;
mod check_compatibility;
mod error;
mod get_metadata;
mod http;
mod run_pivot_reports;
mod run_realtime_report;
mod run_report;
pub mod types;

/// Re-export of `reqwest`, for building a client to pass to
/// [`AnalyticsDataApi::with_client`] without adding the dependency yourself.
pub use reqwest;

pub use batch_run_pivot_reports::BatchRunPivotReportsResponse;
pub use batch_run_reports::BatchRunReportsResponse;
pub use check_compatibility::*;
pub use error::*;
pub use get_metadata::*;
pub use run_pivot_reports::*;
pub use run_realtime_report::*;
pub use run_report::*;

use crate::batch_run_pivot_reports::BatchRunPivotReportsRequestBody;
use crate::batch_run_reports::BatchRunReportsRequestBody;
use crate::types::{RunPivotReportResponse, RunReportResponse};
use serde_json::Value;
use std::time::Duration;

const DEFAULT_BASE_URL: &str = "https://analyticsdata.googleapis.com/v1beta";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);

/// Client for the Google Analytics 4 (GA4) Data API v1beta.
///
/// Holds one HTTP client that every call reuses, so create it once and share it
/// (it is cheap to clone). Tokens are not stored; pass one to each call.
///
/// Each method takes an OAuth2 access token (`&str`) and a numeric GA4
/// property ID (e.g. `"123456789"`).
///
/// ```rust,no_run
/// use google_analytics_api_ga4::AnalyticsDataApi;
///
/// # async fn example() -> Result<(), google_analytics_api_ga4::GoogleApiError> {
/// let api = AnalyticsDataApi::new();
/// let metadata = api.get_metadata("token", "123456789").await?;
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct AnalyticsDataApi {
    base_url: String,
    client: reqwest::Client,
    timeout: Option<Duration>,
}

impl Default for AnalyticsDataApi {
    fn default() -> Self {
        Self::new()
    }
}

impl AnalyticsDataApi {
    /// Client for Google's endpoint. Requests time out after 120 seconds
    /// (a 250,000-row report can take a while).
    ///
    /// # Panics
    ///
    /// Like `reqwest::Client::new`, if the TLS backend or the system
    /// configuration cannot be initialized.
    pub fn new() -> Self {
        AnalyticsDataApi {
            base_url: DEFAULT_BASE_URL.to_string(),
            client: reqwest::Client::new(),
            timeout: Some(DEFAULT_TIMEOUT),
        }
    }

    /// Uses `client` for every request (proxy, timeout, ...). The 120 second
    /// default timeout no longer applies; the timeout of `client` does.
    pub fn with_client(mut self, client: reqwest::Client) -> Self {
        self.client = client;
        self.timeout = None;
        self
    }

    /// Sends requests to `base_url` instead of
    /// `https://analyticsdata.googleapis.com/v1beta`, e.g. a mock server in tests.
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    fn url(&self, property: &str, method: &str) -> String {
        format!("{}/properties/{}{}", self.base_url, property, method)
    }

    /// Runs multiple pivot reports in a single API request.
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/batchRunPivotReports>
    pub async fn batch_run_pivot_reports(
        &self,
        token: &str,
        property: &str,
        requests: &[RunPivotReportRequest],
    ) -> Result<BatchRunPivotReportsResponse, GoogleApiError> {
        self.post(
            &self.url(property, ":batchRunPivotReports"),
            token,
            &BatchRunPivotReportsRequestBody { requests },
        )
        .await
    }

    /// Runs up to 5 reports in a single API request.
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/batchRunReports>
    pub async fn batch_run_reports(
        &self,
        token: &str,
        property: &str,
        requests: &[RunReportRequest],
    ) -> Result<BatchRunReportsResponse, GoogleApiError> {
        self.post(
            &self.url(property, ":batchRunReports"),
            token,
            &BatchRunReportsRequestBody { requests },
        )
        .await
    }

    /// Checks which dimensions and metrics can be combined in a report.
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/checkCompatibility>
    pub async fn check_compatibility(
        &self,
        token: &str,
        property: &str,
        request: &CheckCompatibilityRequest,
    ) -> Result<CheckCompatibilityResponse, GoogleApiError> {
        self.post(&self.url(property, ":checkCompatibility"), token, request)
            .await
    }

    /// Lists all dimensions and metrics available on a property, including custom definitions.
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/getMetadata>
    pub async fn get_metadata(
        &self,
        token: &str,
        property: &str,
    ) -> Result<GetMetadataResponse, GoogleApiError> {
        self.get(&self.url(property, "/metadata"), token).await
    }

    /// Runs a pivot-table style report.
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/runPivotReport>
    pub async fn run_pivot_report(
        &self,
        token: &str,
        property: &str,
        request: &RunPivotReportRequest,
    ) -> Result<RunPivotReportResponse, GoogleApiError> {
        self.post(&self.url(property, ":runPivotReport"), token, request)
            .await
    }

    /// Returns realtime event data for the last 30 minutes (e.g. active users).
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/runRealtimeReport>
    pub async fn run_realtime_report(
        &self,
        token: &str,
        property: &str,
        request: &RunRealtimeReportRequest,
    ) -> Result<RunReportResponse, GoogleApiError> {
        self.post(&self.url(property, ":runRealtimeReport"), token, request)
            .await
    }

    /// Runs a report of dimensions and metrics over a date range.
    ///
    /// <https://developers.google.com/analytics/devguides/reporting/data/v1/rest/v1beta/properties/runReport>
    pub async fn run_report(
        &self,
        token: &str,
        property: &str,
        request: &RunReportRequest,
    ) -> Result<RunReportResponse, GoogleApiError> {
        self.post(&self.url(property, ":runReport"), token, request)
            .await
    }

    /// Same request as [`AnalyticsDataApi::run_report`], but returns the response
    /// as Google sent it, so fields this crate has no type for are kept.
    pub async fn run_report_raw(
        &self,
        token: &str,
        property: &str,
        request: &RunReportRequest,
    ) -> Result<Value, GoogleApiError> {
        self.post(&self.url(property, ":runReport"), token, request)
            .await
    }
}
