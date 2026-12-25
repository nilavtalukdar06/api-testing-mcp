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
