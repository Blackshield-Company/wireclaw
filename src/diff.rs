//! Request comparison and diff utilities.
//!
//! Compare two captured requests/responses and show structural differences.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

use crate::models::Exchange;

/// Result of comparing two exchanges.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffResult {
    pub request_id_a: String,
    pub request_id_b: String,
    pub differences: Vec<DiffItem>,
    pub summary: DiffSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffItem {
    pub field: String,
    pub kind: DiffKind,
    pub left: Option<String>,
    pub right: Option<String>,
    pub nested: Option<Vec<DiffItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Added,
    Removed,
    Changed,
    Same,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffSummary {
    pub total_differences: usize,
    pub header_differences: usize,
    pub body_differences: usize,
    pub status_different: bool,
    pub latency_different: bool,
}

/// Compare two exchanges and return a detailed diff.
pub fn compare_exchanges(a: &Exchange, b: &Exchange) -> DiffResult {
    let mut differences = Vec::new();
    let mut header_diffs = 0;
    let mut body_diffs = 0;
    let mut status_diff = false;
    let mut latency_diff = false;

    // Compare request methods
    if a.request.method != b.request.method {
        differences.push(DiffItem {
            field: "request.method".to_string(),
            kind: DiffKind::Changed,
            left: Some(a.request.method.clone()),
            right: Some(b.request.method.clone()),
            nested: None,
        });
    }

    // Compare request paths
    if a.request.path != b.request.path {
        differences.push(DiffItem {
            field: "request.path".to_string(),
            kind: DiffKind::Changed,
            left: Some(a.request.path.clone()),
            right: Some(b.request.path.clone()),
            nested: None,
        });
    }

    // Compare request hosts
    if a.request.host != b.request.host {
        differences.push(DiffItem {
            field: "request.host".to_string(),
            kind: DiffKind::Changed,
            left: Some(a.request.host.clone()),
            right: Some(b.request.host.clone()),
            nested: None,
        });
    }

    // Compare request headers
    let header_diff = compare_headers(&a.request.headers, &b.request.headers);
    if !header_diff.is_empty() {
        header_diffs = header_diff.len();
        differences.push(DiffItem {
            field: "request.headers".to_string(),
            kind: DiffKind::Changed,
            left: None,
            right: None,
            nested: Some(header_diff),
        });
    }

    // Compare request bodies
    let body_diff = compare_bodies(a.request.body.as_deref(), b.request.body.as_deref());
    if !body_diff.is_empty() {
        body_diffs = body_diff.len();
        differences.push(DiffItem {
            field: "request.body".to_string(),
            kind: DiffKind::Changed,
            left: None,
            right: None,
            nested: Some(body_diff),
        });
    }

    // Compare responses
    match (&a.response, &b.response) {
        (Some(ra), Some(rb)) => {
            if ra.status != rb.status {
                status_diff = true;
                differences.push(DiffItem {
                    field: "response.status".to_string(),
                    kind: DiffKind::Changed,
                    left: Some(ra.status.to_string()),
                    right: Some(rb.status.to_string()),
                    nested: None,
                });
            }

            if ra.status_text != rb.status_text {
                differences.push(DiffItem {
                    field: "response.status_text".to_string(),
                    kind: DiffKind::Changed,
                    left: Some(ra.status_text.clone()),
                    right: Some(rb.status_text.clone()),
                    nested: None,
                });
            }

            if ra.latency_ms != rb.latency_ms {
                latency_diff = true;
                differences.push(DiffItem {
                    field: "response.latency_ms".to_string(),
                    kind: DiffKind::Changed,
                    left: Some(ra.latency_ms.to_string()),
                    right: Some(rb.latency_ms.to_string()),
                    nested: None,
                });
            }

            let resp_header_diff = compare_headers(&ra.headers, &rb.headers);
            if !resp_header_diff.is_empty() {
                header_diffs += resp_header_diff.len();
                differences.push(DiffItem {
                    field: "response.headers".to_string(),
                    kind: DiffKind::Changed,
                    left: None,
                    right: None,
                    nested: Some(resp_header_diff),
                });
            }

            let resp_body_diff = compare_bodies(ra.body.as_deref(), rb.body.as_deref());
            if !resp_body_diff.is_empty() {
                body_diffs += resp_body_diff.len();
                differences.push(DiffItem {
                    field: "response.body".to_string(),
                    kind: DiffKind::Changed,
                    left: None,
                    right: None,
                    nested: Some(resp_body_diff),
                });
            }
        }
        (Some(_), None) => {
            differences.push(DiffItem {
                field: "response".to_string(),
                kind: DiffKind::Removed,
                left: Some("present".to_string()),
                right: None,
                nested: None,
            });
        }
        (None, Some(_)) => {
            differences.push(DiffItem {
                field: "response".to_string(),
                kind: DiffKind::Added,
                left: None,
                right: Some("present".to_string()),
                nested: None,
            });
        }
        (None, None) => {}
    }

    let other_diffs = differences
        .iter()
        .filter(|item| {
            !matches!(
                item.field.as_str(),
                "request.headers" | "response.headers" | "request.body" | "response.body"
            )
        })
        .count();

    DiffResult {
        request_id_a: a.request.id.clone(),
        request_id_b: b.request.id.clone(),
        differences,
        summary: DiffSummary {
            total_differences: header_diffs + body_diffs + other_diffs,
            header_differences: header_diffs,
            body_differences: body_diffs,
            status_different: status_diff,
            latency_different: latency_diff,
        },
    }
}

fn compare_headers(a: &HashMap<String, String>, b: &HashMap<String, String>) -> Vec<DiffItem> {
    let mut diffs = Vec::new();
    let mut all_keys: std::collections::HashSet<&String> = a.keys().collect();
    all_keys.extend(b.keys());

    for key in all_keys {
        let a_val = a.get(key);
        let b_val = b.get(key);

        match (a_val, b_val) {
            (Some(av), Some(bv)) => {
                if av != bv {
                    diffs.push(DiffItem {
                        field: key.clone(),
                        kind: DiffKind::Changed,
                        left: Some(av.clone()),
                        right: Some(bv.clone()),
                        nested: None,
                    });
                }
            }
            (Some(av), None) => {
                diffs.push(DiffItem {
                    field: key.clone(),
                    kind: DiffKind::Removed,
                    left: Some(av.clone()),
                    right: None,
                    nested: None,
                });
            }
            (None, Some(bv)) => {
                diffs.push(DiffItem {
                    field: key.clone(),
                    kind: DiffKind::Added,
                    left: None,
                    right: Some(bv.clone()),
                    nested: None,
                });
            }
            (None, None) => {}
        }
    }

    diffs
}

fn compare_bodies(a: Option<&[u8]>, b: Option<&[u8]>) -> Vec<DiffItem> {
    let mut diffs = Vec::new();

    match (a, b) {
        (Some(a_body), Some(b_body)) => {
            // Try to compare as JSON
            if let (Ok(a_json), Ok(b_json)) = (
                serde_json::from_slice::<Value>(a_body),
                serde_json::from_slice::<Value>(b_body),
            ) {
                diffs.extend(compare_json_values(&a_json, &b_json, ""));
            } else {
                // Compare as strings
                let a_str = String::from_utf8_lossy(a_body);
                let b_str = String::from_utf8_lossy(b_body);
                if a_str != b_str {
                    diffs.push(DiffItem {
                        field: "body".to_string(),
                        kind: DiffKind::Changed,
                        left: Some(a_str.to_string()),
                        right: Some(b_str.to_string()),
                        nested: None,
                    });
                }
            }
        }
        (Some(_), None) => {
            diffs.push(DiffItem {
                field: "body".to_string(),
                kind: DiffKind::Removed,
                left: Some("present".to_string()),
                right: None,
                nested: None,
            });
        }
        (None, Some(_)) => {
            diffs.push(DiffItem {
                field: "body".to_string(),
                kind: DiffKind::Added,
                left: None,
                right: Some("present".to_string()),
                nested: None,
            });
        }
        (None, None) => {}
    }

    diffs
}

fn compare_json_values(a: &Value, b: &Value, path: &str) -> Vec<DiffItem> {
    let mut diffs = Vec::new();

    match (a, b) {
        (Value::Object(a_map), Value::Object(b_map)) => {
            let mut all_keys: std::collections::HashSet<&String> = a_map.keys().collect();
            all_keys.extend(b_map.keys());

            for key in all_keys {
                let new_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{}.{}", path, key)
                };

                match (a_map.get(key), b_map.get(key)) {
                    (Some(av), Some(bv)) => {
                        diffs.extend(compare_json_values(av, bv, &new_path));
                    }
                    (Some(_), None) => {
                        diffs.push(DiffItem {
                            field: new_path,
                            kind: DiffKind::Removed,
                            left: Some(format_json(a_map.get(key).unwrap())),
                            right: None,
                            nested: None,
                        });
                    }
                    (None, Some(_)) => {
                        diffs.push(DiffItem {
                            field: new_path,
                            kind: DiffKind::Added,
                            left: None,
                            right: Some(format_json(b_map.get(key).unwrap())),
                            nested: None,
                        });
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(a_arr), Value::Array(b_arr)) => {
            let max_len = a_arr.len().max(b_arr.len());
            for i in 0..max_len {
                let new_path = format!("{}[{}]", path, i);
                match (a_arr.get(i), b_arr.get(i)) {
                    (Some(av), Some(bv)) => {
                        diffs.extend(compare_json_values(av, bv, &new_path));
                    }
                    (Some(_), None) => {
                        diffs.push(DiffItem {
                            field: new_path,
                            kind: DiffKind::Removed,
                            left: Some(format_json(a_arr.get(i).unwrap())),
                            right: None,
                            nested: None,
                        });
                    }
                    (None, Some(_)) => {
                        diffs.push(DiffItem {
                            field: new_path,
                            kind: DiffKind::Added,
                            left: None,
                            right: Some(format_json(b_arr.get(i).unwrap())),
                            nested: None,
                        });
                    }
                    (None, None) => {}
                }
            }
        }
        _ => {
            if a != b {
                diffs.push(DiffItem {
                    field: path.to_string(),
                    kind: DiffKind::Changed,
                    left: Some(format_json(a)),
                    right: Some(format_json(b)),
                    nested: None,
                });
            }
        }
    }

    diffs
}

fn format_json(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        _ => value.to_string(),
    }
}

/// Format a diff result for terminal display.
pub fn format_diff_terminal(result: &DiffResult) -> String {
    let mut output = String::new();
    output.push_str("\n🦞 Wireclaw Diff\n");
    output.push_str(&format!(
        "  {} vs {}\n\n",
        result.request_id_a, result.request_id_b
    ));

    if result.summary.total_differences == 0 {
        output.push_str("  ✅ No differences found!\n");
        return output;
    }

    output.push_str(&format!(
        "  Summary: {} differences ({} headers, {} body)\n\n",
        result.summary.total_differences,
        result.summary.header_differences,
        result.summary.body_differences
    ));

    for item in &result.differences {
        output.push_str(&format_diff_item(item, 0));
    }

    output
}

fn format_diff_item(item: &DiffItem, depth: usize) -> String {
    let indent = "  ".repeat(depth + 1);
    let mut output = String::new();

    let emoji = match item.kind {
        DiffKind::Added => "➕",
        DiffKind::Removed => "➖",
        DiffKind::Changed => "🔀",
        DiffKind::Same => "✅",
    };

    match (&item.left, &item.right) {
        (Some(left), Some(right)) => {
            output.push_str(&format!(
                "{}{} {}: {} → {}\n",
                indent, emoji, item.field, left, right
            ));
        }
        (Some(left), None) => {
            output.push_str(&format!("{}{} {}: {}\n", indent, emoji, item.field, left));
        }
        (None, Some(right)) => {
            output.push_str(&format!("{}{} {}: {}\n", indent, emoji, item.field, right));
        }
        (None, None) => {
            if let Some(ref nested) = item.nested {
                output.push_str(&format!("{}{} {}:\n", indent, emoji, item.field));
                for child in nested {
                    output.push_str(&format_diff_item(child, depth + 1));
                }
            }
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exchange(id: &str) -> Exchange {
        Exchange {
            request: crate::models::CapturedRequest {
                id: id.to_string(),
                method: "GET".to_string(),
                url: "https://example.com/health".to_string(),
                path: "/health".to_string(),
                host: "example.com".to_string(),
                headers: HashMap::new(),
                body: None,
                timestamp: chrono::DateTime::from_timestamp(0, 0).unwrap(),
                session: "test".to_string(),
            },
            response: None,
        }
    }

    #[test]
    fn test_method_only_diff_is_counted() {
        let a = exchange("a");
        let mut b = exchange("b");
        b.request.method = "POST".to_string();

        let result = compare_exchanges(&a, &b);
        assert_eq!(result.differences.len(), 1);
        assert_eq!(result.summary.total_differences, 1);
        assert!(!format_diff_terminal(&result).contains("No differences found"));
    }

    fn response(
        request_id: &str,
        status: u16,
        status_text: &str,
        latency_ms: u64,
    ) -> crate::models::CapturedResponse {
        crate::models::CapturedResponse {
            id: format!("response-{request_id}"),
            request_id: request_id.to_string(),
            status,
            status_text: status_text.to_string(),
            headers: HashMap::new(),
            body: None,
            timestamp: chrono::DateTime::from_timestamp(0, 0).unwrap(),
            latency_ms,
        }
    }

    #[test]
    fn nested_json_changes_include_array_and_membership_differences() {
        let mut a = exchange("a");
        let mut b = exchange("b");
        a.request.body =
            Some(br#"{"user":{"name":"Ada","roles":["admin","user"]},"obsolete":true}"#.to_vec());
        b.request.body =
            Some(br#"{"user":{"name":"Grace","roles":["admin","editor"],"active":true}}"#.to_vec());

        let result = compare_exchanges(&a, &b);

        assert_eq!(result.differences.len(), 1);
        assert_eq!(result.summary.total_differences, 4);
        assert_eq!(result.summary.header_differences, 0);
        assert_eq!(result.summary.body_differences, 4);
        let body = &result.differences[0];
        assert_eq!(body.field, "request.body");
        let nested = body.nested.as_ref().unwrap();
        assert_eq!(nested.len(), 4);

        let name = nested
            .iter()
            .find(|item| item.field == "user.name")
            .unwrap();
        assert!(matches!(&name.kind, DiffKind::Changed));
        assert_eq!(name.left.as_deref(), Some("Ada"));
        assert_eq!(name.right.as_deref(), Some("Grace"));

        let role = nested
            .iter()
            .find(|item| item.field == "user.roles[1]")
            .unwrap();
        assert!(matches!(&role.kind, DiffKind::Changed));
        assert_eq!(role.left.as_deref(), Some("user"));
        assert_eq!(role.right.as_deref(), Some("editor"));

        let active = nested
            .iter()
            .find(|item| item.field == "user.active")
            .unwrap();
        assert!(matches!(&active.kind, DiffKind::Added));
        assert_eq!(active.left, None);
        assert_eq!(active.right.as_deref(), Some("true"));

        let obsolete = nested.iter().find(|item| item.field == "obsolete").unwrap();
        assert!(matches!(&obsolete.kind, DiffKind::Removed));
        assert_eq!(obsolete.left.as_deref(), Some("true"));
        assert_eq!(obsolete.right, None);

        let output = format_diff_terminal(&result);
        assert!(output.contains("Summary: 4 differences (0 headers, 4 body)"));
        assert!(output.contains("user.name"));
        assert!(output.contains("user.roles[1]"));
        assert!(output.contains("user.active"));
        assert!(output.contains("obsolete"));
    }

    #[test]
    fn json_object_key_order_does_not_create_a_difference() {
        let mut a = exchange("a");
        let mut b = exchange("b");
        a.request.body = Some(br#"{"first":1,"second":[2,3]}"#.to_vec());
        b.request.body = Some(br#"{"second":[2,3],"first":1}"#.to_vec());

        let result = compare_exchanges(&a, &b);

        assert!(result.differences.is_empty());
        assert_eq!(result.summary.total_differences, 0);
        assert!(format_diff_terminal(&result).contains("No differences found"));
    }

    #[test]
    fn header_diff_distinguishes_changed_removed_and_added_values() {
        let mut a = exchange("a");
        let mut b = exchange("b");
        a.request
            .headers
            .insert("x-change".to_string(), "old".to_string());
        a.request
            .headers
            .insert("x-remove".to_string(), "gone".to_string());
        b.request
            .headers
            .insert("x-change".to_string(), "new".to_string());
        b.request
            .headers
            .insert("x-add".to_string(), "here".to_string());

        let result = compare_exchanges(&a, &b);

        assert_eq!(result.differences.len(), 1);
        assert_eq!(result.summary.total_differences, 3);
        assert_eq!(result.summary.header_differences, 3);
        assert_eq!(result.summary.body_differences, 0);
        let nested = result.differences[0].nested.as_ref().unwrap();
        assert_eq!(nested.len(), 3);

        let changed = nested.iter().find(|item| item.field == "x-change").unwrap();
        assert!(matches!(&changed.kind, DiffKind::Changed));
        assert_eq!(changed.left.as_deref(), Some("old"));
        assert_eq!(changed.right.as_deref(), Some("new"));

        let removed = nested.iter().find(|item| item.field == "x-remove").unwrap();
        assert!(matches!(&removed.kind, DiffKind::Removed));
        assert_eq!(removed.left.as_deref(), Some("gone"));
        assert_eq!(removed.right, None);

        let added = nested.iter().find(|item| item.field == "x-add").unwrap();
        assert!(matches!(&added.kind, DiffKind::Added));
        assert_eq!(added.left, None);
        assert_eq!(added.right.as_deref(), Some("here"));
    }

    #[test]
    fn response_status_text_and_latency_are_all_reported() {
        let mut a = exchange("a");
        let mut b = exchange("b");
        a.response = Some(response("a", 200, "OK", 10));
        b.response = Some(response("b", 503, "Unavailable", 25));

        let result = compare_exchanges(&a, &b);

        assert_eq!(result.differences.len(), 3);
        assert_eq!(result.summary.total_differences, 3);
        assert!(result.summary.status_different);
        assert!(result.summary.latency_different);
        let status = result
            .differences
            .iter()
            .find(|item| item.field == "response.status")
            .unwrap();
        assert_eq!(status.left.as_deref(), Some("200"));
        assert_eq!(status.right.as_deref(), Some("503"));
        let status_text = result
            .differences
            .iter()
            .find(|item| item.field == "response.status_text")
            .unwrap();
        assert_eq!(status_text.left.as_deref(), Some("OK"));
        assert_eq!(status_text.right.as_deref(), Some("Unavailable"));
        let latency = result
            .differences
            .iter()
            .find(|item| item.field == "response.latency_ms")
            .unwrap();
        assert_eq!(latency.left.as_deref(), Some("10"));
        assert_eq!(latency.right.as_deref(), Some("25"));
    }
}
