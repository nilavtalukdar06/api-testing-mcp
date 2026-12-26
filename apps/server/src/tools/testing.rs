use serde_json::{Map, Value};

use super::registry::{Arguments, Registry};
use super::{adds, destroys, read_only};
use crate::db::{read, write};
use crate::error::Result;
use crate::models::{Id, Level, Phase, TestType};
use crate::schemas::{GeneratedTests, RETURNED_FIELDS, StepSpec, TestCaseInput, TestCaseSpec};
use crate::services::generation::builder::happy_path_cases;
use crate::services::generation::context::{
    EndpointContext, load_context, load_contexts, select_contexts,
};
use crate::services::generation::drafts::{recall, remember};
use crate::services::generation::edge_cases::edge_cases;
use crate::services::generation::security_tests::security_cases;
use crate::services::generation::workflows::build_workflow;
use crate::services::suites::CaseChanges;
use crate::services::{coverage, suites};

const MAX_CASES: usize = 60;

arguments! {
    struct GenerateCases {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "Endpoint IDs or \"METHOD /path\" strings")]
        #[schemars(length(min = 1))]
        endpoints: Vec<String>,
        #[schemars(length(min = 1))]
        test_types: Vec<TestType>,
    }

    struct OneEndpoint {
        #[schemars(description = "Endpoint ID from list_endpoints or inspect_endpoint")]
        endpoint_id: Id,
    }

    struct GenerateWorkflow {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
        #[schemars(description = "Steps in order, e.g. 'log in, then create an order, then get the order'. Use 'METHOD /path' in a step for an exact endpoint.")]
        workflow_description: String,
    }

    struct OneApi {
        #[schemars(description = "ID of a registered API")]
        api_id: Id,
    }

    struct OneCase {
        #[schemars(description = "Test case ID from list_test_suites")]
        test_case_id: Id,
    }

    struct UpdateCase {
        #[schemars(description = "Test case ID from list_test_suites")]
        test_case_id: Id,
        name: Option<String>,
        description: Option<String>,
        test_type: Option<TestType>,
        priority: Option<Level>,
        phase: Option<Phase>,
        #[schemars(description = "False leaves the case out of suite runs")]
        is_enabled: Option<bool>,
        #[schemars(description = "Replaces all steps; start from those get_test_case returns")]
        #[schemars(length(min = 1))]
        steps: Option<Vec<StepSpec>>,
    }

    struct OneSuite {
        #[schemars(description = "Suite ID from list_test_suites")]
        suite_id: Id,
    }
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct SaveSuite {
    #[schemars(description = "Suite name, unique for the API")]
    name: String,
    #[schemars(description = "draft_id strings of generated cases, or full test cases")]
    #[schemars(length(min = 1))]
    test_cases: Vec<TestCaseInput>,
}

impl Arguments for SaveSuite {
    fn prepare(arguments: &mut Map<String, Value>) {
        drop_returned_fields(arguments);
    }
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct AddCases {
    #[schemars(description = "Suite ID from list_test_suites")]
    suite_id: Id,
    #[schemars(description = "draft_id strings of generated cases, or full test cases")]
    #[schemars(length(min = 1))]
    test_cases: Vec<TestCaseInput>,
}

impl Arguments for AddCases {
    fn prepare(arguments: &mut Map<String, Value>) {
        drop_returned_fields(arguments);
    }
}

fn drop_returned_fields(arguments: &mut Map<String, Value>) {
    let cases = arguments
        .get_mut("test_cases")
        .and_then(Value::as_array_mut);
    for case in cases.into_iter().flatten().filter_map(Value::as_object_mut) {
        case.retain(|field, _| !RETURNED_FIELDS.contains(&field.as_str()));
    }
}

fn resolve(cases: Vec<TestCaseInput>) -> Result<Vec<TestCaseSpec>> {
    let resolved = cases.into_iter().map(|case| match case {
        TestCaseInput::Draft(draft_id) => recall(&draft_id),
        TestCaseInput::Spec(spec) => Ok(*spec),
    });
    resolved.collect()
}

fn generate(targets: &[EndpointContext], test_types: &[TestType]) -> GeneratedTests {
    let mut cases = Vec::new();
    let mut notes = Vec::new();
    for (index, test_type) in test_types.iter().enumerate() {
        if test_types[..index].contains(test_type) {
            continue;
        }
        cases.extend(targets.iter().flat_map(|target| match test_type {
            TestType::HappyPath => happy_path_cases(target),
            TestType::EdgeCase => edge_cases(target),
            TestType::Security => security_cases(target),
        }));
    }
    if test_types.contains(&TestType::Security) {
        let public: Vec<_> = targets
            .iter()
            .filter(|target| !target.secured)
            .map(|target| target.label())
            .collect();
        if !public.is_empty() {
            notes.push(format!(
                "No security tests for {}: the spec declares no authentication there",
                public.join(", ")
            ));
        }
    }
    if cases.len() > MAX_CASES {
        notes.push(format!(
            "Returned {MAX_CASES} of {} cases; ask for fewer endpoints or test types to get the \
             rest",
            cases.len()
        ));
        cases.truncate(MAX_CASES);
    }
    cases.sort_by_key(|case| {
        case.test_type == TestType::HappyPath && case.steps[0].request.method == "DELETE"
    });
    GeneratedTests {
        api_id: targets[0].api_id,
        test_cases: remember(cases),
        notes,
    }
}

pub fn register(tools: &mut Registry) {
    tools.tool(
        "generate_test_cases",
        "Generate test cases for endpoints. Nothing is saved or sent; save the ones to keep with \
         save_test_suite.",
        read_only(),
        |GenerateCases {
             api_id,
             endpoints,
             test_types,
         }| {
            read(|db| {
                let targets = select_contexts(load_contexts(db, api_id)?, &endpoints)?;
                Ok(generate(&targets, &test_types))
            })
        },
    );
    tools.tool(
        "generate_edge_cases",
        "Generate boundary and invalid-input test cases for one endpoint.",
        read_only(),
        |OneEndpoint { endpoint_id }| {
            read(|db| {
                Ok(generate(
                    &[load_context(db, endpoint_id)?],
                    &[TestType::EdgeCase],
                ))
            })
        },
    );
    tools.tool(
        "generate_security_tests",
        "Generate authentication and authorization test cases for one endpoint.",
        read_only(),
        |OneEndpoint { endpoint_id }| {
            read(|db| {
                Ok(generate(
                    &[load_context(db, endpoint_id)?],
                    &[TestType::Security],
                ))
            })
        },
    );
    tools.tool(
        "generate_workflow_tests",
        "Generate a multi-endpoint test that passes IDs and tokens between steps. Matching is by \
         keywords, so check the chosen endpoints.",
        read_only(),
        |GenerateWorkflow {
             api_id,
             workflow_description,
         }| {
            read(|db| {
                let contexts = load_contexts(db, api_id)?;
                let (case, notes) = build_workflow(&workflow_description, &contexts)?;
                Ok(GeneratedTests {
                    api_id,
                    test_cases: remember(vec![case]),
                    notes,
                })
            })
        },
    );
    tools.tool(
        "save_test_suite",
        "Save test cases as a suite. All must belong to one API.",
        adds(),
        |SaveSuite { name, test_cases }| {
            let cases = resolve(test_cases)?;
            write(|db| suites::save_test_suite(db, &name, &cases))
        },
    );
    tools.list_tool(
        "list_test_suites",
        "List an API's saved test suites.",
        read_only(),
        |OneApi { api_id }| read(|db| suites::list_test_suites(db, api_id)),
    );
    tools.tool(
        "add_test_cases",
        "Add test cases to the end of an existing suite.",
        adds(),
        |AddCases {
             suite_id,
             test_cases,
         }| {
            let cases = resolve(test_cases)?;
            write(|db| suites::add_test_cases(db, suite_id, &cases))
        },
    );
    tools.tool(
        "get_test_case",
        "Get a saved test case with its requests, assertions and extractions.",
        read_only(),
        |OneCase { test_case_id }| {
            read(|db| suites::describe_case(db, suites::get_case(db, test_case_id)?))
        },
    );
    tools.tool(
        "update_test_case",
        "Change a saved test case. Omitted fields stay as they are. Past results of removed steps \
         and assertions are deleted.",
        destroys().idempotent(true),
        |UpdateCase {
             test_case_id,
             name,
             description,
             test_type,
             priority,
             phase,
             is_enabled,
             steps,
         }| {
            let changes = CaseChanges {
                name,
                description,
                test_type,
                priority,
                phase,
                is_enabled,
                steps,
            };
            write(|db| suites::update_test_case(db, test_case_id, changes))
        },
    );
    tools.tool(
        "delete_test_suite",
        "Permanently delete a suite with its test cases, executions and baselines.",
        destroys(),
        |OneSuite { suite_id }| write(|db| suites::delete_test_suite(db, suite_id)),
    );
    tools.tool(
        "get_test_coverage",
        "Show which endpoints have saved tests, which have none, and which test types are missing.",
        read_only(),
        |OneApi { api_id }| read(|db| coverage::test_coverage(db, api_id)),
    );
}
