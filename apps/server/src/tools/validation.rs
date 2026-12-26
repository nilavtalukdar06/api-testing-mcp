use serde_json::{Map, Value};

use super::read_only;
use super::registry::Registry;
use crate::db::read;
use crate::models::Id;
use crate::schemas::{
    AssertionDetail, AssertionReport, AssertionSpec, SchemaValidationResult, Violation,
};
use crate::services::checks::compare::compare;
use crate::services::checks::contract::validate_contract;
use crate::services::checks::json_schema::Checker;
use crate::services::checks::responses::load_response;
use crate::services::runs::assertions::evaluate;

arguments! {
    struct ValidateSchema {
        #[schemars(description = "execution_id returned by execute_request")]
        execution_id: Id,
        #[schemars(description = "JSON Schema for the body")]
        schema: Map<String, Value>,
    }

    struct AssertResponse {
        #[schemars(description = "execution_id returned by execute_request")]
        execution_id: Id,
        #[schemars(length(min = 1, max = 100))]
        assertions: Vec<AssertionSpec>,
    }

    struct CompareResponses {
        #[schemars(description = "execution_id returned by execute_request")]
        execution_id_1: Id,
        #[schemars(description = "execution_id returned by execute_request")]
        execution_id_2: Id,
        #[schemars(description = "Paths expected to differ, e.g. body.created_at, body.items[*].id, headers.server or status")]
        ignore: Option<Vec<String>>,
    }

    struct ValidateContract {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "execution_id returned by execute_request")]
        execution_id: Id,
    }
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "validate_response_schema",
        "Validate a response body against a JSON Schema. `$ref`s to URLs are not fetched.",
        read_only(),
        |ValidateSchema {
             execution_id,
             schema,
         }| {
            let schema = Value::Object(schema);
            let checker = Checker::for_user(&schema)?;
            let response = read(|db| load_response(db, execution_id))?;
            let (error_count, errors) = match response.json()? {
                Some(body) => checker.check(&body, &response),
                None => {
                    let [location, message, rule] = ["body", "Not JSON", "json"].map(String::from);
                    (
                        1,
                        vec![Violation {
                            location,
                            message,
                            rule,
                        }],
                    )
                }
            };
            Ok(SchemaValidationResult {
                valid: error_count == 0,
                error_count,
                errors,
            })
        },
    );
    tools.tool(
        "assert_response",
        "Check a response against assertions on its status, headers, body and duration.",
        read_only(),
        |AssertResponse {
             execution_id,
             assertions,
         }| {
            let response = read(|db| load_response(db, execution_id))?;
            let results: Vec<_> = assertions
                .into_iter()
                .map(
                    |AssertionSpec {
                         field,
                         operator,
                         expected,
                     }| {
                        let verdict = evaluate(&field, operator, &expected, &response.outcome);
                        AssertionDetail {
                            field,
                            operator,
                            expected,
                            actual: response.show(&verdict.actual),
                            passed: verdict.passed,
                            message: verdict.message.map(|message| response.show_text(&message)),
                        }
                    },
                )
                .collect();
            let failed = results.iter().filter(|result| !result.passed).count();
            Ok(AssertionReport {
                passed: failed == 0,
                total: results.len(),
                failed,
                results,
            })
        },
    );
    tools.tool(
        "compare_responses",
        "Compare the status, headers and body of two responses. Headers that normally vary, such \
         as date, are left out.",
        read_only(),
        |CompareResponses {
             execution_id_1,
             execution_id_2,
             ignore,
         }| {
            read(|db| {
                let first = load_response(db, execution_id_1)?;
                let second = load_response(db, execution_id_2)?;
                Ok(compare(&first, &second, &ignore.unwrap_or_default()))
            })
        },
    );
    tools.tool(
        "validate_api_contract",
        "Check a response's status, content type and body against the API's discovered \
         OpenAPI/Swagger document.",
        read_only(),
        |ValidateContract {
             api_id,
             execution_id,
         }| { read(|db| validate_contract(db, api_id, execution_id)) },
    );
}
