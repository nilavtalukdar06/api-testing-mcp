use std::fmt;

use chrono::{NaiveDateTime, Utc};
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, Null, ToSql, ValueRef};
use rusqlite::{Connection, Row};
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

use crate::compat;
use crate::db::{Table, first, select};
use crate::error::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(uuid::Uuid);

impl Id {
    pub fn new() -> Self {
        Id(uuid::Uuid::new_v4())
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromSql for Id {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        uuid::Uuid::parse_str(value.as_str()?)
            .map(Id)
            .map_err(|error| FromSqlError::Other(Box::new(error)))
    }
}

impl ToSql for Id {
    fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
        self.0.simple().to_string().to_sql(to)
    }
}

impl JsonSchema for Id {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Id".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string", "format": "uuid"})
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time(pub NaiveDateTime);

impl Time {
    pub fn now() -> Self {
        Time(Utc::now().naive_utc())
    }

    pub fn short(&self) -> String {
        self.0.format("%Y-%m-%d %H:%M:%S").to_string()
    }

    fn write(&self, separator: char) -> String {
        let micros = self.0.and_utc().timestamp_subsec_micros();
        let day = self.0.format("%Y-%m-%d");
        let time = self.0.format("%H:%M:%S");
        if micros == 0 {
            return format!("{day}{separator}{time}");
        }
        format!("{day}{separator}{time}.{micros:06}")
    }
}

impl FromSql for Time {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        NaiveDateTime::parse_from_str(value.as_str()?, "%Y-%m-%d %H:%M:%S%.f")
            .map(Time)
            .map_err(|error| FromSqlError::Other(Box::new(error)))
    }
}

impl ToSql for Time {
    fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
        self.0
            .format("%Y-%m-%d %H:%M:%S%.6f")
            .to_string()
            .to_sql(to)
    }
}

impl Serialize for Time {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.write('T'))
    }
}

impl JsonSchema for Time {
    fn inline_schema() -> bool {
        true
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Time".into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "string"})
    }
}

pub struct Json(pub Value);

impl FromSql for Json {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        Ok(Json(match value {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(number) => number.into(),
            ValueRef::Real(number) => number.into(),
            _ => serde_json::from_str(value.as_str()?)
                .map_err(|error| FromSqlError::Other(Box::new(error)))?,
        }))
    }
}

pub struct AsJson<'a>(pub &'a Value);

impl ToSql for AsJson<'_> {
    fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
        match self.0 {
            Value::Null => Null.to_sql(to),
            value => compat::dumps(value).to_sql(to),
        }
    }
}

macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[derive(Serialize, Deserialize, JsonSchema)]
        #[schemars(inline)]
        #[allow(clippy::enum_variant_names)]
        pub enum $name { $(#[serde(rename = $text)] $variant),+ }

        #[allow(dead_code)]
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($text => Ok($name::$variant),)+
                    other => Err(FromSqlError::Other(
                        format!(concat!("unknown ", stringify!($name), " {:?}"), other).into(),
                    )),
                }
            }
        }

        impl ToSql for $name {
            fn to_sql(&self, to: Assign<'_>) -> rusqlite::Result<()> {
                self.as_str().to_sql(to)
            }
        }
    };
}

string_enum!(TestType { HappyPath = "happy_path", EdgeCase = "edge_case", Security = "security" });
string_enum!(Phase { Setup = "setup", Test = "test", Cleanup = "cleanup" });
string_enum!(Level { Low = "low", Medium = "medium", High = "high", Critical = "critical" });
string_enum!(Operator {
    Equals = "equals",
    NotEquals = "not_equals",
    In = "in",
    NotIn = "not_in",
    Exists = "exists",
    Type = "type",
    Contains = "contains",
    LessThan = "less_than",
});
string_enum!(RunStatus {
    Pending = "pending",
    Running = "running",
    Completed = "completed",
    Failed = "failed",
    Cancelled = "cancelled",
});
string_enum!(StepStatus { Passed = "passed", Failed = "failed", Skipped = "skipped" });
string_enum!(RegressionType {
    StatusChange = "status_change",
    SchemaChange = "schema_change",
    BehaviorChange = "behavior_change",
});
string_enum!(AuthType {
    Bearer = "bearer",
    ApiKey = "api_key",
    Basic = "basic",
    OAuth2 = "oauth2",
});

impl RunStatus {
    pub fn is_active(self) -> bool {
        matches!(self, RunStatus::Pending | RunStatus::Running)
    }
}

macro_rules! table {
    ($(#[$meta:meta])* $name:ident in $table:literal {
        $($field:ident: $type:ty $(as $wrapper:ident)?),+ $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Clone, Debug)]
        pub struct $name { $(pub $field: $type),+ }

        impl Table for $name {
            const NAME: &'static str = $table;
            fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
                Ok($name { $($field: table!(@read row, $field $(, $wrapper)?)),+ })
            }
        }
    };
    (@read $row:ident, $field:ident) => { $row.get(stringify!($field))? };
    (@read $row:ident, $field:ident, Json) => { $row.get::<_, Json>(stringify!($field))?.0 };
}

table!(Api in "apis" {
    id: Id,
    project_id: Id,
    name: String,
    description: Option<String>,
    base_url: String,
    spec_url: Option<String>,
    default_environment_id: Option<Id>,
    created_at: Time,
    updated_at: Time,
});

table!(Environment in "environments" {
    id: Id,
    api_id: Id,
    name: String,
    base_url: String,
    is_active: bool,
    created_at: Time,
});

table!(Variable in "environment_variables" {
    id: Id,
    key: String,
    value_encrypted: String,
    is_secret: bool,
});

table!(ApiSpec in "api_specs" {
    id: Id,
    version: String,
    source_url: Option<String>,
    spec_document: Value as Json,
    content_hash: String,
});

table!(Endpoint in "endpoints" {
    id: Id,
    api_spec_id: Id,
    method: String,
    path: String,
    operation_id: Option<String>,
    summary: Option<String>,
    tags: Value as Json,
});

table!(AuthProfile in "auth_profiles" {
    auth_type: AuthType,
    configuration: Value as Json,
});

table!(
    RequestExecution in "request_executions" {
        id: Id,
        api_id: Option<Id>,
        environment_id: Option<Id>,
        method: String,
        url: String,
        status_code: Option<i64>,
        duration_ms: Option<i64>,
        error_message: Option<String>,
        payload_encrypted: String,
        created_at: Time,
    }
);

table!(TestSuite in "test_suites" {
    id: Id,
    api_id: Id,
    name: String,
    description: Option<String>,
    created_at: Time,
});

table!(TestCase in "test_cases" {
    id: Id,
    suite_id: Id,
    name: String,
    description: Option<String>,
    test_type: TestType,
    priority: Level,
    phase: Phase,
    execution_order: i64,
    is_enabled: bool,
});

table!(TestStep in "test_steps" {
    id: Id,
    endpoint_id: Option<Id>,
    step_order: i64,
    name: String,
    request_config: Value as Json,
    extract_variables: Value as Json,
    timeout_ms: Option<i64>,
});

table!(Assertion in "assertions" {
    id: Id,
    test_step_id: Option<Id>,
    field: String,
    operator: Operator,
    expected_value: Value as Json,
});

table!(TestExecution in "test_executions" {
    id: Id,
    suite_id: Id,
    environment_id: Id,
    status: RunStatus,
    total_tests: i64,
    passed_tests: i64,
    failed_tests: i64,
    started_at: Option<Time>,
    completed_at: Option<Time>,
    created_at: Time,
});

table!(StepResult in "step_results" {
    id: Id,
    test_case_id: Id,
    test_step_id: Id,
    status: StepStatus,
    request_data: Value as Json,
    response_data: Value as Json,
    actual_status_code: Option<i64>,
    duration_ms: Option<i64>,
    error_message: Option<String>,
});

table!(TestBaseline in "test_baselines" {
    id: Id,
    suite_id: Id,
    execution_id: Id,
    name: String,
    created_at: Time,
});

table!(BaselineResult in "baseline_results" {
    test_case_id: Id,
    response_snapshot: Value as Json,
});

table!(RegressionResult in "regression_results" {
    test_case_id: Id,
    regression_type: RegressionType,
    severity: Level,
    actual_data: Value as Json,
});

impl Api {
    pub fn environments(&self, db: &Connection) -> Result<Vec<Environment>> {
        select(db, "WHERE api_id = ? ORDER BY rowid", [self.id])
    }

    pub fn active_environment(&self, db: &Connection) -> Result<Option<Environment>> {
        first(db, "WHERE id = ?", [self.default_environment_id])
    }
}

impl Environment {
    pub fn variables(&self, db: &Connection) -> Result<Vec<Variable>> {
        select(db, "WHERE environment_id = ? ORDER BY rowid", [self.id])
    }
}

impl TestSuite {
    pub fn test_cases(&self, db: &Connection) -> Result<Vec<TestCase>> {
        select(
            db,
            "WHERE suite_id = ? ORDER BY execution_order, rowid",
            [self.id],
        )
    }

    pub fn baselines(&self, db: &Connection) -> Result<Vec<TestBaseline>> {
        select(
            db,
            "WHERE suite_id = ? ORDER BY created_at, rowid",
            [self.id],
        )
    }
}

impl TestCase {
    pub fn steps(&self, db: &Connection) -> Result<Vec<TestStep>> {
        select(
            db,
            "WHERE test_case_id = ? ORDER BY step_order, rowid",
            [self.id],
        )
    }

    pub fn assertions(&self, db: &Connection) -> Result<Vec<Assertion>> {
        select(db, "WHERE test_case_id = ? ORDER BY rowid", [self.id])
    }
}
