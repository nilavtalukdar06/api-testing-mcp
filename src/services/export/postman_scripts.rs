use serde_json::{Map, Value, json};

use crate::compat::{dumps, head, text};
use crate::error::Result;
use crate::models::{Assertion, Operator};
use crate::services::execution::extraction::{Segment, path_segments, split_root};

const HELPERS: &str = "\
let body;
try { body = pm.response.json(); } catch (e) { body = pm.response.text(); }
const get = (node, path) => path.reduce((value, key) =>
    value !== null && typeof value === 'object' &&
    Object.prototype.hasOwnProperty.call(value, key) ? value[key] : undefined, node);
const header = (name) => pm.response.headers.has(name) ? pm.response.headers.get(name) : undefined;
const typeOf = (value) => value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value;";

fn js(text: &str) -> String {
    dumps(&text.into())
}

fn value(source: &str, path: &str) -> Result<String> {
    match source {
        "status" => return Ok("pm.response.code".to_string()),
        "duration_ms" => return Ok("pm.response.responseTime".to_string()),
        _ => {}
    }
    let segments: Vec<Value> = path_segments(path)?
        .into_iter()
        .map(|segment| match segment {
            Segment::Name(name) => name.into(),
            Segment::Index(index) => index.into(),
        })
        .collect();
    let name = || js(&segments.iter().map(text).collect::<Vec<_>>().join("."));
    Ok(match source {
        "headers" => format!("header({})", name()),
        "cookies" => format!("pm.cookies.get({})", name()),
        _ => format!("get(body, {})", dumps(&json!(segments))),
    })
}

fn check(operator: Operator, expected: &Value) -> String {
    let want = dumps(expected);
    match operator {
        Operator::Equals => format!("pm.expect(actual).to.eql({want});"),
        Operator::NotEquals => {
            format!("if (actual !== undefined) pm.expect(actual).to.not.eql({want});")
        }
        Operator::In => format!("pm.expect({want}).to.deep.include(actual);"),
        Operator::NotIn => {
            format!("if (actual !== undefined) pm.expect({want}).to.not.deep.include(actual);")
        }
        Operator::Exists => {
            let negation = if *expected == Value::Bool(false) {
                ""
            } else {
                "not."
            };
            format!("pm.expect(actual).to.{negation}be.undefined;")
        }
        Operator::Type if expected == "integer" => {
            "pm.expect(Number.isInteger(actual)).to.be.true;".to_string()
        }
        Operator::Type => format!("pm.expect(typeOf(actual)).to.eql({want});"),
        Operator::Contains => format!(
            "if (typeOf(actual) === 'object') pm.expect(actual).to.have.property({want});\n    \
             else pm.expect(actual).to.include({want});"
        ),
        Operator::LessThan => format!("pm.expect(actual).to.be.below({want});"),
    }
}

pub fn test_script(assertions: &[Assertion], extract: &Map<String, Value>) -> Result<Vec<String>> {
    let mut parts = vec![HELPERS.to_string()];
    if assertions.is_empty() {
        parts.push(
            "pm.test('status is below 400', () => \
             pm.expect(pm.response.code).to.be.below(400));"
                .to_string(),
        );
    }
    for Assertion {
        field,
        operator,
        expected_value,
        ..
    } in assertions
    {
        let title = format!("{field} {operator} {}", dumps(expected_value));
        let Some((source, path)) = split_root(field, &["status", "headers", "body", "duration_ms"])
        else {
            let title = js(&title);
            parts.push(format!(
                "pm.test({title}, () => pm.expect.fail('unknown field'));"
            ));
            continue;
        };
        parts.push(format!(
            "pm.test({}, () => {{\n    const actual = {};\n    {}\n}});",
            js(head(&title, 200)),
            value(source, path)?,
            check(*operator, expected_value)
        ));
    }
    for (name, expression) in extract {
        let expression = text(expression);
        let roots = ["status", "headers", "cookies", "body", "$"];
        let Some((source, path)) = split_root(expression.trim(), &roots) else {
            continue;
        };
        let source = if source == "$" { "body" } else { source };
        parts.push(format!(
            "{{\n    const value = {};\n    if (value !== undefined && value !== null) \
             pm.collectionVariables.set({}, typeof value === 'string' ? value : \
             JSON.stringify(value));\n}}",
            value(source, path)?,
            js(name)
        ));
    }
    Ok(parts.join("\n").split('\n').map(str::to_string).collect())
}
