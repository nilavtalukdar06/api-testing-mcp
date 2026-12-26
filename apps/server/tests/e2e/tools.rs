use std::fs;

use serde_json::{Value, json};

use crate::support::{Client, DataDir, list, test_data};

#[test]
fn tools_are_as_agreed() {
    let root = DataDir::new();
    let found = Client::start(&root).request("tools/list", json!({}))["tools"].take();
    let path = test_data("tools.json");
    if std::env::var_os("UPDATE_TOOLS").is_some() {
        let lines: Vec<_> = list(&found).iter().map(Value::to_string).collect();
        fs::write(&path, format!("[\n{}\n]\n", lines.join(",\n"))).unwrap();
    }
    let agreed: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let names = |tools: &Value| -> Vec<Value> {
        list(tools)
            .iter()
            .map(|tool| tool["name"].clone())
            .collect()
    };
    assert_eq!(names(&found), names(&agreed));
    for (found, agreed) in list(&found).iter().zip(list(&agreed)) {
        assert_eq!(found, agreed, "{}", agreed["name"]);
    }
}

fn assert_schema_objects(schema: &Value, path: &str) {
    assert!(
        schema.is_object(),
        "{path} is {schema}, which some clients reject"
    );
    for key in ["properties", "$defs"] {
        for (name, inner) in schema[key].as_object().into_iter().flatten() {
            assert_schema_objects(inner, &format!("{path}.{key}.{name}"));
        }
    }
    if let Some(items) = schema.get("items") {
        assert_schema_objects(items, &format!("{path}.items"));
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        for inner in schema[key].as_array().into_iter().flatten() {
            assert_schema_objects(inner, &format!("{path}.{key}"));
        }
    }
}

#[test]
fn schemas_suit_strict_clients() {
    let root = DataDir::new();
    let found = Client::start(&root).request("tools/list", json!({}))["tools"].take();
    for tool in list(&found) {
        for key in ["inputSchema", "outputSchema"] {
            let path = format!("{}.{key}", tool["name"]);
            assert_eq!(tool[key]["type"], "object", "{path}");
            assert_schema_objects(&tool[key], &path);
        }
    }
}
