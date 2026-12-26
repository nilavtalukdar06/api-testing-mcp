use std::collections::{HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard};

use super::builder::variable_name;
use crate::compat::quoted;
use crate::error::Result;
use crate::models::Id;
use crate::schemas::{StepSpec, TestCaseDraft, TestCaseSpec};
use crate::services::execution::templating::PLACEHOLDER;
use crate::tool_error;

const MAX_DRAFTS: usize = 2000;

static DRAFTS: Mutex<VecDeque<(String, TestCaseSpec)>> = Mutex::new(VecDeque::new());

fn drafts() -> MutexGuard<'static, VecDeque<(String, TestCaseSpec)>> {
    DRAFTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn required_variables(steps: &[StepSpec]) -> Vec<String> {
    let mut provided = HashSet::new();
    let mut required = Vec::new();
    for step in steps {
        let request = serde_json::to_string(&step.request).unwrap_or_default();
        for found in PLACEHOLDER.captures_iter(&request) {
            let name = found[1].to_string();
            if !provided.contains(&name) && !required.contains(&name) {
                required.push(name);
            }
        }
        provided.extend(step.extract.keys().map(|name| variable_name(name)));
    }
    required
}

pub fn remember(cases: Vec<TestCaseSpec>) -> Vec<TestCaseDraft> {
    let mut drafts = drafts();
    let remembered = cases
        .into_iter()
        .map(|case| {
            let draft_id = format!("draft-{}", &Id::new().to_string()[..8]);
            drafts.push_back((draft_id.clone(), case.clone()));
            TestCaseDraft {
                requires_variables: required_variables(&case.steps),
                case: case.into(),
                draft_id,
            }
        })
        .collect();
    while drafts.len() > MAX_DRAFTS {
        drafts.pop_front();
    }
    remembered
}

pub fn recall(draft_id: &str) -> Result<TestCaseSpec> {
    let drafts = drafts();
    let draft = drafts.iter().rev().find(|(id, _)| id == draft_id);
    draft.map(|(_, case)| case.clone()).ok_or_else(|| {
        tool_error!(
            "Unknown draft {}; generate the test cases again",
            quoted(draft_id)
        )
    })
}
