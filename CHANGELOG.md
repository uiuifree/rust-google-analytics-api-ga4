# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-08

### Changed

- **Breaking:** `AnalyticsDataApi` is a client. Build it with `AnalyticsDataApi::new()` and call
  the methods on it: `api.run_report(token, property, &request)`. Tokens are still passed on every
  call. "Upgrading from 0.3" in the README lists every change.
- **Breaking:** requests are taken by reference, and `batch_run_reports` and
  `batch_run_pivot_reports` take a slice (`&[RunReportRequest]`, `&[RunPivotReportRequest]`).
- **Breaking:** new public fields (listed under Added) on `RunReportRequest`,
  `RunPivotReportRequest`, `GetMetadataResponse`, `Filter`, `ResponseMetaData` and
  `PropertyQuota`. Struct literals that list every field need `..Default::default()`.
- Requests time out after 120 seconds.
- Minimum supported Rust version is 1.88, now declared in `Cargo.toml`.

### Added

- `AnalyticsDataApi::with_client` and `with_base_url`: your own `reqwest` client (with its own
  timeout), and another endpoint (for example a mock server in tests). `reqwest` is re-exported.
- `run_report_raw` returns Google's runReport answer as `serde_json::Value`, with every field.
- Fields of the v1beta API that were missing: `comparisons` (with the `Comparison` type) on
  `RunReportRequest` and `RunPivotReportRequest`, `comparisons` (`ComparisonMetadata`) on
  `GetMetadataResponse`, `Filter::empty_filter` (`EmptyFilter`),
  `ResponseMetaData::sampling_metadatas` (`SamplingMetadata`) and `data_truncation_reasons`
  (`DataTruncationReason`, `DataTruncationDateRange`), and
  `PropertyQuota::tokens_per_project_per_hour`.
