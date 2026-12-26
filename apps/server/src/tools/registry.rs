use std::sync::Arc;

use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool, ToolAnnotations};
use schemars::JsonSchema;
use schemars::transform::{RecursiveTransform, ReplaceBoolSchemas, Transform};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::arguments;
use crate::error::{Error, Result};

pub trait Arguments: DeserializeOwned + JsonSchema {
    fn prepare(_arguments: &mut Map<String, Value>) {}
}

#[derive(serde::Deserialize, JsonSchema)]
#[schemars(description = "Arguments of a tool that takes none.")]
#[serde(deny_unknown_fields)]
pub struct NoArguments {}

impl Arguments for NoArguments {}

#[derive(Serialize, JsonSchema)]
#[schemars(description = "Structured results must be objects, so lists are wrapped in one.")]
struct Wrapped<T> {
    result: Vec<T>,
}

type Handler = Box<dyn Fn(Map<String, Value>) -> Result<CallToolResult> + Send + Sync>;

struct Entry {
    definition: Tool,
    handler: Handler,
}

#[derive(Default)]
pub struct Registry {
    entries: Vec<Entry>,
}

impl Registry {
    pub fn tool<A: Arguments, R: Serialize + JsonSchema>(
        &mut self,
        name: &'static str,
        description: &'static str,
        hints: ToolAnnotations,
        run: impl Fn(A) -> Result<R> + Send + Sync + 'static,
    ) {
        self.add::<A, R>(name, description, hints, move |arguments| {
            let result = serde_json::to_value(run(arguments)?)?;
            Ok((result.to_string(), result))
        });
    }

    pub fn list_tool<A: Arguments, R: Serialize + JsonSchema>(
        &mut self,
        name: &'static str,
        description: &'static str,
        hints: ToolAnnotations,
        run: impl Fn(A) -> Result<Vec<R>> + Send + Sync + 'static,
    ) {
        self.add::<A, Wrapped<R>>(name, description, hints, move |arguments| {
            let result = run(arguments)?;
            let text = serde_json::to_string(&result)?;
            Ok((text, serde_json::to_value(Wrapped { result })?))
        });
    }

    fn add<A: Arguments, R: JsonSchema>(
        &mut self,
        name: &'static str,
        description: &'static str,
        hints: ToolAnnotations,
        run: impl Fn(A) -> Result<(String, Value)> + Send + Sync + 'static,
    ) {
        let input = schema_of::<A>();
        let mut definition = Tool::new(name, description, input.clone());
        definition.title = Some(title(name));
        definition.output_schema = Some(schema_of::<R>());
        definition.annotations = Some(hints);
        let handler = move |mut arguments: Map<String, Value>| {
            A::prepare(&mut arguments);
            let checked = arguments::check(&input, Value::Object(arguments))?;
            let arguments = serde_json::from_value(checked)
                .map_err(|error| Error::Tool(format!("Invalid arguments: {error}")))?;
            let (text, structured) = run(arguments)?;
            let mut result = CallToolResult::success(vec![ContentBlock::text(text)]);
            result.structured_content = Some(structured);
            Ok(result)
        };
        self.entries.push(Entry {
            definition,
            handler: Box::new(handler),
        });
    }

    pub fn definitions(&self) -> Vec<Tool> {
        self.entries
            .iter()
            .map(|entry| entry.definition.clone())
            .collect()
    }

    pub fn call(&self, name: &str, arguments: Map<String, Value>) -> CallToolResult {
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.definition.name == name)
        else {
            return failure(format!("Unknown tool: '{name}'"));
        };
        match (entry.handler)(arguments) {
            Ok(result) => result,
            Err(Error::Tool(message)) => failure(message),
            Err(Error::Internal(message)) => {
                eprintln!("Error in tool {name}: {message}");
                failure(format!("Error calling tool '{name}': {message}"))
            }
        }
    }
}

pub fn failure(message: String) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message)])
}

fn schema_of<T: JsonSchema>() -> Arc<JsonObject> {
    let mut schema = schemars::SchemaGenerator::default().into_root_schema_for::<T>();
    let mut without_booleans = ReplaceBoolSchemas::default();
    without_booleans.skip_additional_properties = true;
    without_booleans.transform(&mut schema);
    RecursiveTransform(|schema: &mut schemars::Schema| {
        if schema.get("format").is_some_and(|format| format != "uuid") {
            schema.remove("format");
        }
    })
    .transform(&mut schema);
    let Value::Object(mut schema) = schema.to_value() else {
        return Arc::default();
    };
    for key in ["$schema", "title", "description"] {
        schema.remove(key);
    }
    schema
        .entry("properties")
        .or_insert_with(|| Map::new().into());
    Arc::new(schema)
}

fn title(name: &str) -> String {
    let words = name.split('_').map(|word| {
        let (first, rest) = word.split_at(1);
        first.to_uppercase() + rest
    });
    words.collect::<Vec<_>>().join(" ")
}
