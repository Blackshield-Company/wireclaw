//! Search and filter module for captured traffic.

use anyhow::Result;
use sqlx::SqlitePool;

use crate::db;
use crate::models::{Exchange, Filter};

pub struct SearchEngine {
    pool: SqlitePool,
}

impl SearchEngine {
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    pub async fn search(&self, query: &str, field: &str, session: &str) -> Result<Vec<Exchange>> {
        let mut filter = Filter {
            session: Some(session.to_string()),
            ..Filter::default()
        };

        match field.to_lowercase().as_str() {
            "method" => filter.method = Some(query.to_uppercase()),
            "path" => filter.path_pattern = Some(query.to_string()),
            "host" => filter.host = Some(query.to_string()),
            "status" => {
                filter.status_code = Some(
                    query
                        .parse()
                        .map_err(|e| anyhow::anyhow!("invalid status code: {e}"))?,
                )
            }
            "body" => filter.body_contains = Some(query.to_string()),
            "all" => filter.all = Some(query.to_string()),
            _ => filter.path_pattern = Some(query.to_string()),
        }

        db::search_exchanges(&self.pool, &filter).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CapturedRequest, CapturedResponse, Session};
    use std::collections::{HashMap, HashSet};
    use tempfile::TempDir;

    fn timestamp(seconds: i64) -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::from_timestamp(1_700_000_000 + seconds, 0).unwrap()
    }

    async fn setup() -> (SqlitePool, TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let pool = db::init_db(&dir.path().join("search.db")).await.unwrap();
        (pool, dir)
    }

    async fn add_session(pool: &SqlitePool, name: &str) {
        let session = Session {
            name: name.to_string(),
            created_at: timestamp(0),
            updated_at: timestamp(0),
            request_count: 0,
            db_path: "search.db".to_string(),
        };
        db::create_session(pool, &session).await.unwrap();
    }

    fn request(
        id: &str,
        method: &str,
        path: &str,
        host: &str,
        body: Option<&[u8]>,
        session: &str,
        seconds: i64,
    ) -> CapturedRequest {
        CapturedRequest {
            id: id.to_string(),
            method: method.to_string(),
            url: format!("http://{host}{path}"),
            path: path.to_string(),
            host: host.to_string(),
            headers: HashMap::new(),
            body: body.map(<[u8]>::to_vec),
            timestamp: timestamp(seconds),
            session: session.to_string(),
        }
    }

    fn response(request_id: &str, status: u16, body: Option<&[u8]>) -> CapturedResponse {
        CapturedResponse {
            id: format!("response-{request_id}"),
            request_id: request_id.to_string(),
            status,
            status_text: status.to_string(),
            headers: HashMap::new(),
            body: body.map(<[u8]>::to_vec),
            timestamp: timestamp(10),
            latency_ms: 1,
        }
    }

    #[tokio::test]
    async fn method_search_normalizes_case_and_scopes_results_to_session() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "alpha").await;
        add_session(&pool, "beta").await;
        for req in [
            request("alpha-get", "GET", "/items", "alpha.test", None, "alpha", 1),
            request(
                "alpha-post",
                "POST",
                "/items",
                "alpha.test",
                None,
                "alpha",
                2,
            ),
            request("beta-post", "POST", "/items", "beta.test", None, "beta", 3),
        ] {
            db::store_request(&pool, &req).await.unwrap();
        }
        let engine = SearchEngine::new(pool);

        let results = engine.search("post", "MeThOd", "alpha").await.unwrap();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].request.id, "alpha-post");
        assert_eq!(results[0].request.session, "alpha");
    }

    #[tokio::test]
    async fn path_and_host_search_use_substring_matches() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "main").await;
        for req in [
            request(
                "user",
                "GET",
                "/api/users/42",
                "api.example.com",
                None,
                "main",
                1,
            ),
            request("health", "GET", "/health", "other.test", None, "main", 2),
        ] {
            db::store_request(&pool, &req).await.unwrap();
        }
        let engine = SearchEngine::new(pool);

        let path_results = engine.search("users/", "path", "main").await.unwrap();
        let host_results = engine.search("example.com", "HOST", "main").await.unwrap();

        assert_eq!(path_results.len(), 1);
        assert_eq!(path_results[0].request.id, "user");
        assert_eq!(host_results.len(), 1);
        assert_eq!(host_results[0].request.id, "user");
    }

    #[tokio::test]
    async fn body_search_matches_either_request_or_response_body() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "main").await;
        let request_match = request(
            "request-match",
            "POST",
            "/request",
            "api.test",
            Some(b"needle in request"),
            "main",
            1,
        );
        let response_match = request(
            "response-match",
            "POST",
            "/response",
            "api.test",
            None,
            "main",
            2,
        );
        let unrelated = request(
            "unrelated",
            "POST",
            "/other",
            "api.test",
            Some(b"unrelated request"),
            "main",
            3,
        );
        for req in [&request_match, &response_match, &unrelated] {
            db::store_request(&pool, req).await.unwrap();
        }
        db::store_response(
            &pool,
            &response("response-match", 200, Some(b"needle in response")),
        )
        .await
        .unwrap();
        db::store_response(
            &pool,
            &response("unrelated", 200, Some(b"unrelated response")),
        )
        .await
        .unwrap();
        let engine = SearchEngine::new(pool);

        let results = engine.search("needle", "body", "main").await.unwrap();
        let ids: HashSet<_> = results
            .iter()
            .map(|exchange| exchange.request.id.as_str())
            .collect();

        assert_eq!(results.len(), 2);
        assert_eq!(ids, HashSet::from(["request-match", "response-match"]));
    }

    #[tokio::test]
    async fn all_search_matches_path_host_and_either_body() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "main").await;
        for req in [
            request(
                "path-match",
                "GET",
                "/needle-path",
                "path.test",
                None,
                "main",
                1,
            ),
            request(
                "host-match",
                "GET",
                "/host",
                "needle.example.test",
                None,
                "main",
                2,
            ),
            request(
                "request-body-match",
                "POST",
                "/request-body",
                "request.test",
                Some(b"needle in request"),
                "main",
                3,
            ),
            request(
                "response-body-match",
                "POST",
                "/response-body",
                "response.test",
                None,
                "main",
                4,
            ),
            request(
                "unrelated",
                "GET",
                "/unrelated",
                "unrelated.test",
                Some(b"unrelated request"),
                "main",
                5,
            ),
        ] {
            db::store_request(&pool, &req).await.unwrap();
        }
        db::store_response(
            &pool,
            &response("response-body-match", 200, Some(b"needle in response")),
        )
        .await
        .unwrap();
        let engine = SearchEngine::new(pool);

        let results = engine.search("needle", "AlL", "main").await.unwrap();
        let ids: HashSet<_> = results
            .iter()
            .map(|exchange| exchange.request.id.as_str())
            .collect();

        assert_eq!(results.len(), 4);
        assert_eq!(
            ids,
            HashSet::from([
                "path-match",
                "host-match",
                "request-body-match",
                "response-body-match"
            ])
        );

        for field in ["path", "unknown"] {
            let results = engine.search("needle", field, "main").await.unwrap();
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].request.id, "path-match");
        }
    }

    #[tokio::test]
    async fn status_search_filters_exactly_and_rejects_out_of_range_values() {
        let (pool, _dir) = setup().await;
        add_session(&pool, "main").await;
        for req in [
            request("created", "POST", "/items", "api.test", None, "main", 1),
            request("missing", "GET", "/items/1", "api.test", None, "main", 2),
            request("pending", "GET", "/pending", "api.test", None, "main", 3),
        ] {
            db::store_request(&pool, &req).await.unwrap();
        }
        db::store_response(&pool, &response("created", 201, None))
            .await
            .unwrap();
        db::store_response(&pool, &response("missing", 404, None))
            .await
            .unwrap();
        let engine = SearchEngine::new(pool);

        let results = engine.search("404", "status", "main").await.unwrap();
        let error = engine.search("65536", "status", "main").await.unwrap_err();

        assert_eq!(results.len(), 1);
        assert_eq!(results[0].request.id, "missing");
        assert_eq!(results[0].response.as_ref().unwrap().status, 404);
        assert!(error.to_string().contains("invalid status code"));
    }
}
