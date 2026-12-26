//! SARIF 2.1.0 の出力。GitHub のコードスキャンに載せる。
//!
//! 規則は全てを `tool.driver.rules` に並べ、報告は `ruleIndex` で指す。
//! 列は文字(Unicode スカラー値)単位なので、`columnKind` を `unicodeCodePoints` にする。

use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};
use yogolint_core::{Rule, Severity};

use crate::output::{FileFinding, display_path, message};

const SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";
/// 相対パスの基準。GitHub はリポジトリの根として解決する
const SOURCE_ROOT: &str = "%SRCROOT%";

pub fn print_sarif(findings: &[FileFinding]) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&report(findings))?);
    Ok(())
}

fn report(findings: &[FileFinding]) -> Value {
    let rules: Vec<Value> = Rule::ALL.into_iter().map(rule_descriptor).collect();
    let results: Vec<Value> = findings.iter().map(result).collect();
    json!({
        "$schema": SCHEMA,
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "yogolint",
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": env!("CARGO_PKG_REPOSITORY"),
                    "rules": rules,
                }
            },
            "columnKind": "unicodeCodePoints",
            "results": results,
        }]
    })
}

fn rule_descriptor(rule: Rule) -> Value {
    let mut descriptor = json!({
        "id": rule.as_str(),
        "shortDescription": { "text": rule.description() },
        // README の「規則」の節
        "helpUri": concat!(env!("CARGO_PKG_REPOSITORY"), "#%E8%A6%8F%E5%89%87"),
    });
    // 辞書の項目ごとに重大度を持つ規則は、既定の重大度を書かない
    if let Some(severity) = rule.default_severity() {
        descriptor["defaultConfiguration"] = json!({ "level": level(severity) });
    }
    descriptor
}

fn result(file_finding: &FileFinding) -> Value {
    let finding = &file_finding.finding;
    let text = if finding.identifier.is_empty() {
        message(finding)
    } else {
        format!("{}: {}", finding.identifier, message(finding))
    };
    let location = finding.location;
    let mut region = json!({ "startLine": location.line, "startColumn": location.column });
    if location.end_column > location.column {
        region["endColumn"] = json!(location.end_column);
    }
    let mut properties = json!({ "identifier": finding.identifier, "word": finding.word });
    if !finding.suggestions.is_empty() {
        properties["suggestions"] = json!(finding.suggestions);
    }
    json!({
        "ruleId": finding.rule.as_str(),
        "ruleIndex": Rule::ALL.iter().position(|rule| *rule == finding.rule),
        "level": level(finding.severity),
        "message": { "text": text },
        "locations": [{
            "physicalLocation": {
                "artifactLocation": artifact_location(&file_finding.path),
                "region": region,
            }
        }],
        "properties": properties,
    })
}

fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
        Severity::None => "none",
    }
}

/// 相対パスは `%SRCROOT%` からの相対 URI、絶対パスは file URI にする
fn artifact_location(path: &Path) -> Value {
    let text = display_path(path);
    if path.is_absolute() {
        // Windows の C:/… は file:///C:/…、それ以外の /… は file:///…
        let slash = if text.starts_with('/') { "" } else { "/" };
        json!({ "uri": format!("file://{slash}{}", encode_uri_path(&text)) })
    } else {
        json!({ "uri": encode_uri_path(&text), "uriBaseId": SOURCE_ROOT })
    }
}

/// URI のパスに使えない文字(空白・`%`・`#`・`?`・英数字以外の文字など)を、UTF-8 のバイトごとに `%XX` にする
fn encode_uri_path(path: &str) -> String {
    let mut encoded_path = String::with_capacity(path.len());
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:@!$&'()*+,;=".contains(&byte) {
            encoded_path.push(byte as char);
        } else {
            encoded_path.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded_path
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use yogolint_core::{Finding, Kind, Location};

    fn finding(path: &str, rule: Rule, severity: Severity) -> FileFinding {
        FileFinding {
            path: PathBuf::from(path),
            finding: Finding {
                location: Location {
                    line: 3,
                    column: 8,
                    end_column: 11,
                    start_byte: 40,
                    end_byte: 43,
                },
                identifier: "OrderMgr".to_string(),
                kind: Some(Kind::Type),
                word: "mgr".to_string(),
                rule,
                severity,
                message: "mgr: 禁止語 manager の略記".to_string(),
                suggestions: vec!["manager を使わない名前".to_string()],
            },
        }
    }

    #[test]
    fn encodes_characters_not_allowed_in_uri_paths() {
        assert_eq!(encode_uri_path("src/order/model.rs"), "src/order/model.rs");
        assert_eq!(encode_uri_path("my src/a#1.rs"), "my%20src/a%231.rs");
        assert_eq!(encode_uri_path("src/注文.rs"), "src/%E6%B3%A8%E6%96%87.rs");
        assert_eq!(encode_uri_path("C:/work/a.rs"), "C:/work/a.rs");
    }

    #[test]
    fn relative_paths_use_source_root() {
        let location = artifact_location(Path::new("src/lib.rs"));
        assert_eq!(location, json!({ "uri": "src/lib.rs", "uriBaseId": "%SRCROOT%" }));
    }

    #[cfg(unix)]
    #[test]
    fn absolute_paths_become_file_uris() {
        let location = artifact_location(Path::new("/work/my src/lib.rs"));
        assert_eq!(location, json!({ "uri": "file:///work/my%20src/lib.rs" }));
    }

    #[test]
    fn result_points_at_rule_and_word_range() {
        let report = report(&[finding("src/lib.rs", Rule::DeniedWord, Severity::Error)]);
        let run = &report["runs"][0];
        assert_eq!(run["columnKind"], "unicodeCodePoints");
        let rules = run["tool"]["driver"]["rules"].as_array().unwrap();
        assert_eq!(rules.len(), Rule::ALL.len());
        let result = &run["results"][0];
        let index = result["ruleIndex"].as_u64().unwrap() as usize;
        assert_eq!(rules[index]["id"], "denied-word");
        assert_eq!(result["ruleId"], "denied-word");
        assert_eq!(result["level"], "error");
        assert_eq!(
            result["message"]["text"],
            "OrderMgr: mgr: 禁止語 manager の略記(候補: manager を使わない名前)"
        );
        assert_eq!(
            result["locations"][0]["physicalLocation"]["region"],
            json!({ "startLine": 3, "startColumn": 8, "endColumn": 11 })
        );
    }

    #[test]
    fn levels_follow_severity_and_rule_defaults() {
        let report = report(&[finding("src/lib.rs", Rule::UnknownWord, Severity::Info)]);
        assert_eq!(report["runs"][0]["results"][0]["level"], "note");
        let rules = &report["runs"][0]["tool"]["driver"]["rules"];
        // 辞書の項目ごとに重大度を持つ規則は既定を書かない
        assert!(rules[0].get("defaultConfiguration").is_none());
        let unknown = Rule::ALL.iter().position(|rule| *rule == Rule::UnknownWord).unwrap();
        assert_eq!(rules[unknown]["defaultConfiguration"]["level"], "warning");
    }
}
