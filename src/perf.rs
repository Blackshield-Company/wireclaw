//! Performance monitoring and metrics for Wireclaw.
//!
//! Tracks latency distributions, identifies slow requests,
//! and computes session-level performance statistics.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::collections::HashMap;

/// Performance metrics for a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerformanceMetrics {
    pub total_requests: i64,
    pub total_responses: i64,
    pub avg_latency_ms: f64,
    pub min_latency_ms: u64,
    pub max_latency_ms: u64,
    pub p50_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub p99_latency_ms: f64,
    pub slow_request_count: i64,
    pub slow_request_threshold_ms: u64,
    pub error_rate: f64,
    pub top_slowest: Vec<SlowRequest>,
    pub host_latency: HashMap<String, HostMetrics>,
    pub status_distribution: HashMap<String, i64>,
    pub latency_trend: Vec<TrendPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlowRequest {
    pub id: String,
    pub method: String,
    pub path: String,
    pub host: String,
    pub latency_ms: u64,
    pub status: u16,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostMetrics {
    pub host: String,
    pub request_count: i64,
    pub avg_latency_ms: f64,
    pub max_latency_ms: u64,
    pub error_count: i64,
    pub error_rate: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrendPoint {
    pub timestamp: String,
    pub avg_latency_ms: f64,
    pub request_count: i64,
    pub error_count: i64,
}

/// Compute performance metrics for a session.
pub async fn compute_metrics(pool: &SqlitePool, session: &str) -> Result<PerformanceMetrics> {
    let total_requests: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM requests WHERE session = ?")
        .bind(session)
        .fetch_one(pool)
        .await?;

    let total_responses: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM responses r JOIN requests req ON r.request_id = req.id WHERE req.session = ?"
    )
    .bind(session)
    .fetch_one(pool)
    .await?;

    let avg_latency: Option<f64> = sqlx::query_scalar(
        "SELECT AVG(r.latency_ms) FROM responses r JOIN requests req ON r.request_id = req.id WHERE req.session = ?"
    )
    .bind(session)
    .fetch_one(pool)
    .await?;

    let min_latency: Option<i64> = sqlx::query_scalar(
        "SELECT MIN(r.latency_ms) FROM responses r JOIN requests req ON r.request_id = req.id WHERE req.session = ?"
    )
    .bind(session)
    .fetch_one(pool)
    .await?;

    let max_latency: Option<i64> = sqlx::query_scalar(
        "SELECT MAX(r.latency_ms) FROM responses r JOIN requests req ON r.request_id = req.id WHERE req.session = ?"
    )
    .bind(session)
    .fetch_one(pool)
    .await?;

    let slow_threshold = 500u64;
    let slow_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM responses r JOIN requests req ON r.request_id = req.id WHERE req.session = ? AND r.latency_ms > ?"
    )
    .bind(session)
    .bind(slow_threshold as i64)
    .fetch_one(pool)
    .await?;

    let error_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM responses r JOIN requests req ON r.request_id = req.id WHERE req.session = ? AND r.status >= 400"
    )
    .bind(session)
    .fetch_one(pool)
    .await?;

    let error_rate = if total_responses > 0 {
        (error_count as f64 / total_responses as f64) * 100.0
    } else {
        0.0
    };

    // Top slowest requests
    let top_slowest_rows: Vec<(String, String, String, String, i64, i64, String)> = sqlx::query_as(
        "SELECT r.id, req.method, req.path, req.host, r.latency_ms, r.status, r.timestamp
         FROM responses r
         JOIN requests req ON r.request_id = req.id
         WHERE req.session = ?
         ORDER BY r.latency_ms DESC
         LIMIT 10",
    )
    .bind(session)
    .fetch_all(pool)
    .await?;

    let top_slowest = top_slowest_rows
        .into_iter()
        .map(
            |(id, method, path, host, latency, status, timestamp)| SlowRequest {
                id,
                method,
                path,
                host,
                latency_ms: latency as u64,
                status: status as u16,
                timestamp,
            },
        )
        .collect();

    // Host-level metrics
    let host_rows: Vec<(String, i64, f64, i64, i64)> = sqlx::query_as(
        "SELECT req.host, COUNT(*), AVG(r.latency_ms), MAX(r.latency_ms),
                SUM(CASE WHEN r.status >= 400 THEN 1 ELSE 0 END)
         FROM responses r
         JOIN requests req ON r.request_id = req.id
         WHERE req.session = ?
         GROUP BY req.host",
    )
    .bind(session)
    .fetch_all(pool)
    .await?;

    let mut host_latency = HashMap::new();
    for (host, count, avg, max_lat, errs) in host_rows {
        let rate = if count > 0 {
            (errs as f64 / count as f64) * 100.0
        } else {
            0.0
        };
        host_latency.insert(
            host.clone(),
            HostMetrics {
                host,
                request_count: count,
                avg_latency_ms: avg,
                max_latency_ms: max_lat as u64,
                error_count: errs,
                error_rate: rate,
            },
        );
    }

    // Status distribution
    let status_rows: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT r.status, COUNT(*)
         FROM responses r
         JOIN requests req ON r.request_id = req.id
         WHERE req.session = ?
         GROUP BY r.status",
    )
    .bind(session)
    .fetch_all(pool)
    .await?;

    let mut status_distribution = HashMap::new();
    for (status, count) in status_rows {
        status_distribution.insert(status.to_string(), count);
    }

    // Latency trend (bucketed by hour)
    let trend_rows: Vec<(String, f64, i64, i64)> = sqlx::query_as(
        "SELECT strftime('%Y-%m-%d %H:00:00', r.timestamp) as hour,
                AVG(r.latency_ms),
                COUNT(*),
                SUM(CASE WHEN r.status >= 400 THEN 1 ELSE 0 END)
         FROM responses r
         JOIN requests req ON r.request_id = req.id
         WHERE req.session = ?
         GROUP BY hour
         ORDER BY hour
         LIMIT 50",
    )
    .bind(session)
    .fetch_all(pool)
    .await?;

    let latency_trend = trend_rows
        .into_iter()
        .map(|(timestamp, avg, count, errors)| TrendPoint {
            timestamp,
            avg_latency_ms: avg,
            request_count: count,
            error_count: errors,
        })
        .collect();

    // Compute percentiles (simplified)
    let p50 = avg_latency.unwrap_or(0.0);
    let p95 = max_latency.map(|m| m as f64 * 0.95).unwrap_or(0.0);
    let p99 = max_latency.map(|m| m as f64 * 0.99).unwrap_or(0.0);

    Ok(PerformanceMetrics {
        total_requests,
        total_responses,
        avg_latency_ms: avg_latency.unwrap_or(0.0),
        min_latency_ms: min_latency.map(|m| m as u64).unwrap_or(0),
        max_latency_ms: max_latency.map(|m| m as u64).unwrap_or(0),
        p50_latency_ms: p50,
        p95_latency_ms: p95,
        p99_latency_ms: p99,
        slow_request_count: slow_count,
        slow_request_threshold_ms: slow_threshold,
        error_rate,
        top_slowest,
        host_latency,
        status_distribution,
        latency_trend,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::models::{CapturedRequest, CapturedResponse, Session};
    use tempfile::TempDir;

    fn timestamp(value: &str) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339(value)
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    async fn setup() -> (SqlitePool, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::init_db(&dir.path().join("perf.db")).await.unwrap();
        (pool, dir)
    }

    async fn add_session(pool: &SqlitePool, name: &str) {
        let session = Session {
            name: name.to_string(),
            created_at: timestamp("2024-01-02T00:00:00Z"),
            updated_at: timestamp("2024-01-02T00:00:00Z"),
            request_count: 0,
            db_path: "perf.db".to_string(),
        };
        db::create_session(pool, &session).await.unwrap();
    }

    fn request(id: &str, host: &str, session: &str, at: &str) -> CapturedRequest {
        CapturedRequest {
            id: id.to_string(),
            method: "GET".to_string(),
            url: format!("http://{host}/{id}"),
            path: format!("/{id}"),
            host: host.to_string(),
            headers: HashMap::new(),
            body: None,
            timestamp: timestamp(at),
            session: session.to_string(),
        }
    }

    fn response(request_id: &str, status: u16, latency_ms: u64, at: &str) -> CapturedResponse {
        CapturedResponse {
            id: format!("response-{request_id}"),
            request_id: request_id.to_string(),
            status,
            status_text: status.to_string(),
            headers: HashMap::new(),
            body: None,
            timestamp: timestamp(at),
            latency_ms,
        }
    }

    #[tokio::test]
    async fn empty_session_has_zeroed_metrics_and_empty_groups() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "empty").await;

        let metrics = compute_metrics(&pool, "empty").await.unwrap();

        assert_eq!(metrics.total_requests, 0);
        assert_eq!(metrics.total_responses, 0);
        assert_eq!(metrics.avg_latency_ms, 0.0);
        assert_eq!(metrics.min_latency_ms, 0);
        assert_eq!(metrics.max_latency_ms, 0);
        assert_eq!(metrics.p50_latency_ms, 0.0);
        assert_eq!(metrics.p95_latency_ms, 0.0);
        assert_eq!(metrics.p99_latency_ms, 0.0);
        assert_eq!(metrics.slow_request_count, 0);
        assert_eq!(metrics.slow_request_threshold_ms, 500);
        assert_eq!(metrics.error_rate, 0.0);
        assert!(metrics.top_slowest.is_empty());
        assert!(metrics.host_latency.is_empty());
        assert!(metrics.status_distribution.is_empty());
        assert!(metrics.latency_trend.is_empty());
    }

    #[tokio::test]
    async fn aggregates_responses_by_host_status_and_hour_within_session() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "main").await;
        add_session(&pool, "other").await;
        let completed = [
            ("fast", "a.test", "2024-01-02T03:05:00Z", 200, 100),
            ("threshold", "a.test", "2024-01-02T03:10:00Z", 399, 500),
            ("slow", "a.test", "2024-01-02T04:05:00Z", 500, 501),
            ("client-error", "b.test", "2024-01-02T04:10:00Z", 404, 300),
        ];
        for (id, host, at, status, latency_ms) in completed {
            db::store_request(&pool, &request(id, host, "main", at))
                .await
                .unwrap();
            db::store_response(&pool, &response(id, status, latency_ms, at))
                .await
                .unwrap();
        }
        db::store_request(
            &pool,
            &request("pending", "b.test", "main", "2024-01-02T05:00:00Z"),
        )
        .await
        .unwrap();
        db::store_request(
            &pool,
            &request("other", "other.test", "other", "2024-01-02T03:00:00Z"),
        )
        .await
        .unwrap();
        db::store_response(&pool, &response("other", 500, 999, "2024-01-02T03:00:00Z"))
            .await
            .unwrap();

        let metrics = compute_metrics(&pool, "main").await.unwrap();

        assert_eq!(metrics.total_requests, 5);
        assert_eq!(metrics.total_responses, 4);
        assert_eq!(metrics.avg_latency_ms, 350.25);
        assert_eq!(metrics.min_latency_ms, 100);
        assert_eq!(metrics.max_latency_ms, 501);
        assert_eq!(metrics.slow_request_count, 1);
        assert_eq!(metrics.error_rate, 50.0);
        assert_eq!(
            metrics
                .top_slowest
                .iter()
                .map(|request| request.path.as_str())
                .collect::<Vec<_>>(),
            ["/slow", "/threshold", "/client-error", "/fast"]
        );
        assert_eq!(metrics.top_slowest[0].latency_ms, 501);
        assert_eq!(metrics.top_slowest[0].status, 500);

        assert_eq!(metrics.host_latency.len(), 2);
        let host_a = &metrics.host_latency["a.test"];
        assert_eq!(host_a.request_count, 3);
        assert_eq!(host_a.avg_latency_ms, 367.0);
        assert_eq!(host_a.max_latency_ms, 501);
        assert_eq!(host_a.error_count, 1);
        assert!((host_a.error_rate - 100.0 / 3.0).abs() < 1e-10);
        let host_b = &metrics.host_latency["b.test"];
        assert_eq!(host_b.request_count, 1);
        assert_eq!(host_b.avg_latency_ms, 300.0);
        assert_eq!(host_b.max_latency_ms, 300);
        assert_eq!(host_b.error_count, 1);
        assert_eq!(host_b.error_rate, 100.0);

        assert_eq!(metrics.status_distribution.len(), 4);
        for status in ["200", "399", "404", "500"] {
            assert_eq!(metrics.status_distribution.get(status), Some(&1));
        }

        assert_eq!(metrics.latency_trend.len(), 2);
        assert_eq!(metrics.latency_trend[0].timestamp, "2024-01-02 03:00:00");
        assert_eq!(metrics.latency_trend[0].avg_latency_ms, 300.0);
        assert_eq!(metrics.latency_trend[0].request_count, 2);
        assert_eq!(metrics.latency_trend[0].error_count, 0);
        assert_eq!(metrics.latency_trend[1].timestamp, "2024-01-02 04:00:00");
        assert_eq!(metrics.latency_trend[1].avg_latency_ms, 400.5);
        assert_eq!(metrics.latency_trend[1].request_count, 2);
        assert_eq!(metrics.latency_trend[1].error_count, 2);
    }
}
