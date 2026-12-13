//! Tests for the MCP server tools (src/mcp.rs)
//!
//! Calls the tool methods directly — no transport needed — and parses the
//! JSON payload each tool returns inside a `ContentBlock::text`.

use pargen::mcp::{
    GenerateCodeRequest, GetGrammarInfoRequest, LanguageInfo, ParseGrammarRequest,
    VisualizeGrammarRequest,
    PargenServer, ValidateGrammarRequest, ListTargetLanguagesRequest,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::ContentBlock;
use serde_json::Value;

const GRAMMAR: &str = r#"
grammar Calc;
s : e EOF ;
e : e '*' e | e '+' e | INT | '(' e ')' ;
INT : [0-9]+ ;
WS : [ \t\r\n]+ -> skip ;
"#;

fn server() -> PargenServer {
    PargenServer::new()
}

/// Extract and parse the JSON text payload from a CallToolResult.
fn json_payload(result: &rmcp::model::CallToolResult) -> Value {
    let block = result
        .content
        .first()
        .expect("tool result should contain one content block");
    let ContentBlock::Text(text) = block else {
        panic!("expected a text content block, got {block:?}");
    };
    serde_json::from_str(&text.text).expect("tool payload should be JSON")
}

#[tokio::test(flavor = "current_thread")]
async fn parse_grammar_success() {
    let result = server()
        .parse_grammar(Parameters(ParseGrammarRequest {
            grammar_text: GRAMMAR.to_string(),
            filename: "calc.g4".to_string(),
        }))
        .await
        .expect("parse_grammar should not error");
    let json = json_payload(&result);
    assert_eq!(json["success"], true);
    assert_eq!(json["grammar"]["name"], "Calc");
    assert_eq!(json["grammar"]["rules_count"], 4);
    assert_eq!(json["grammar"]["parser_rules_count"], 2);
    assert_eq!(json["grammar"]["lexer_rules_count"], 2);
}

#[tokio::test(flavor = "current_thread")]
async fn parse_grammar_invalid_returns_failure_json() {
    let result = server()
        .parse_grammar(Parameters(ParseGrammarRequest {
            grammar_text: "this is not a grammar {{{".to_string(),
            filename: "bad.g4".to_string(),
        }))
        .await
        .expect("parse_grammar reports parse errors in-band, not as MCP errors");
    let json = json_payload(&result);
    assert_eq!(json["success"], false);
    assert!(!json["error"].as_str().unwrap().is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn validate_grammar_valid() {
    let result = server()
        .validate_grammar(Parameters(ValidateGrammarRequest {
            grammar_text: GRAMMAR.to_string(),
        }))
        .await
        .expect("validate_grammar should not error");
    let json = json_payload(&result);
    assert_eq!(json["success"], true);
    assert_eq!(json["recoverable"], true);
    assert_eq!(json["grammar_name"], "Calc");
    assert_eq!(json["has_errors"], false);
}

#[tokio::test(flavor = "current_thread")]
async fn validate_grammar_invalid() {
    let result = server()
        .validate_grammar(Parameters(ValidateGrammarRequest {
            grammar_text: "grammar ;\n".to_string(),
        }))
        .await
        .expect("validate_grammar should not error");
    let json = json_payload(&result);
    assert_eq!(json["success"], false);
}

#[tokio::test(flavor = "current_thread")]
async fn generate_code_rust() {
    let result = server()
        .generate_code(Parameters(GenerateCodeRequest {
            grammar_text: GRAMMAR.to_string(),
            target_language: "rust".to_string(),
        }))
        .await
        .expect("generate_code should not error");
    let json = json_payload(&result);
    assert_eq!(json["success"], true);
    assert_eq!(json["grammar_name"], "Calc");
    let code = json["code"].as_str().unwrap();
    assert!(code.contains("parse_input"), "generated Rust should expose parse_input");
}

#[tokio::test(flavor = "current_thread")]
async fn generate_code_bad_language_is_mcp_error() {
    let err = server()
        .generate_code(Parameters(GenerateCodeRequest {
            grammar_text: GRAMMAR.to_string(),
            target_language: "cobol".to_string(),
        }))
        .await
        .expect_err("unsupported language should be an MCP error");
    assert_eq!(err.code, rmcp::model::ErrorCode::INVALID_PARAMS);
}

#[tokio::test(flavor = "current_thread")]
async fn generate_code_bad_grammar_is_mcp_error() {
    let err = server()
        .generate_code(Parameters(GenerateCodeRequest {
            grammar_text: "grammar ;".to_string(),
            target_language: "rust".to_string(),
        }))
        .await
        .expect_err("unparseable grammar should be an MCP error");
    assert!(matches!(
        err.code,
        rmcp::model::ErrorCode::INVALID_PARAMS | rmcp::model::ErrorCode::INTERNAL_ERROR
    ));
}

#[tokio::test(flavor = "current_thread")]
async fn get_grammar_info() {
    let result = server()
        .get_grammar_info(Parameters(GetGrammarInfoRequest {
            grammar_text: GRAMMAR.to_string(),
        }))
        .await
        .expect("get_grammar_info should not error");
    let json = json_payload(&result);
    assert_eq!(json["name"], "Calc");
    assert_eq!(json["parser_rules"], serde_json::json!(["s", "e"]));
    assert_eq!(json["lexer_rules"], serde_json::json!(["INT", "WS"]));
    assert_eq!(json["rules_count"], 4);
}

#[tokio::test(flavor = "current_thread")]
async fn get_grammar_info_bad_grammar_is_mcp_error() {
    server()
        .get_grammar_info(Parameters(GetGrammarInfoRequest {
            grammar_text: "not a grammar".to_string(),
        }))
        .await
        .expect_err("unparseable grammar should be an MCP error");
}

#[tokio::test(flavor = "current_thread")]
async fn list_target_languages_matches_supported() {
    let result = server()
        .list_target_languages(Parameters(ListTargetLanguagesRequest {}))
        .await
        .expect("list_target_languages should not error");
    let json = json_payload(&result);
    let languages: Vec<LanguageInfo> =
        serde_json::from_value(json["languages"].clone()).expect("languages should deserialize");

    let mut names: Vec<&str> = languages.iter().map(|l| l.name.as_str()).collect();
    names.sort_unstable();
    let mut expected: Vec<&str> = pargen::codegen::SUPPORTED_LANGUAGES.to_vec();
    expected.sort_unstable();
    assert_eq!(names, expected, "MCP tool list must match SUPPORTED_LANGUAGES");
}

#[test]
fn request_types_deserialize_with_defaults() {
    // filename defaults to "grammar.g4" when omitted
    let req: ParseGrammarRequest =
        serde_json::from_str(r#"{"grammar_text": "grammar G;"}"#).unwrap();
    assert_eq!(req.filename, "grammar.g4");
}

#[tokio::test(flavor = "current_thread")]
async fn generate_code_treesitter_includes_highlights() {
    let result = server()
        .generate_code(Parameters(GenerateCodeRequest {
            grammar_text: GRAMMAR.to_string(),
            target_language: "treesitter".to_string(),
        }))
        .await
        .expect("generate_code should not error");
    let json = json_payload(&result);
    let extra = json["extra_files"].as_object().expect("extra_files should be an object");
    assert!(
        extra.contains_key("calc_highlights.scm"),
        "treesitter generate should include highlights.scm, got keys: {:?}",
        extra.keys().collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "current_thread")]
async fn visualize_grammar_returns_html() {
    let result = server()
        .visualize_grammar(Parameters(VisualizeGrammarRequest {
            grammar_text: GRAMMAR.to_string(),
        }))
        .await
        .expect("visualize_grammar should not error");
    let json = json_payload(&result);
    assert_eq!(json["success"], true);
    assert_eq!(json["grammar_name"], "Calc");
    let html = json["html"].as_str().unwrap();
    assert!(html.contains("<h1>Calc</h1>"));
    assert!(html.contains("class=\"el rule\""));
}
