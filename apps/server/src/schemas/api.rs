use rusqlite::Connection;
use schemars::JsonSchema;
use serde::Serialize;

use crate::db::first;
use crate::error::Result;
use crate::models::{Api, Environment, Id, Time};

#[derive(Serialize, JsonSchema)]
pub struct ApiSummary {
    pub id: Id,
    pub name: String,
    pub base_url: String,
    pub spec_url: Option<String>,
    pub active_environment_id: Option<Id>,
    pub active_environment_name: Option<String>,
    pub effective_base_url: String,
}

impl ApiSummary {
    pub fn new(db: &Connection, api: &Api) -> Result<Self> {
        let active = api.active_environment(db)?;
        Ok(ApiSummary {
            id: api.id,
            name: api.name.clone(),
            base_url: api.base_url.clone(),
            spec_url: api.spec_url.clone(),
            active_environment_id: active.as_ref().map(|e| e.id),
            active_environment_name: active.as_ref().map(|e| e.name.clone()),
            effective_base_url: active.map_or_else(|| api.base_url.clone(), |e| e.base_url),
        })
    }
}

#[derive(Serialize, JsonSchema)]
pub struct ApiDetails {
    #[serde(flatten)]
    summary: ApiSummary,
    description: Option<String>,
    workspace: String,
    project: String,
    environments: Vec<EnvironmentInfo>,
    created_at: Time,
    updated_at: Time,
}

impl ApiDetails {
    pub fn load(db: &Connection, api_id: Id) -> Result<Self> {
        let api = crate::services::apis::get_api(db, api_id)?;
        let (workspace, project) = db.query_row(
            "SELECT w.name, p.name FROM projects p JOIN workspaces w ON w.id = p.workspace_id
             WHERE p.id = ?",
            [api.project_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let mut environments = api.environments(db)?;
        environments.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(ApiDetails {
            summary: ApiSummary::new(db, &api)?,
            description: api.description,
            workspace,
            project,
            environments: environments
                .iter()
                .map(|environment| EnvironmentInfo::new(db, environment))
                .collect::<Result<_>>()?,
            created_at: api.created_at,
            updated_at: api.updated_at,
        })
    }
}

#[derive(Serialize, JsonSchema)]
pub struct UnregisteredApi {
    pub id: Id,
    pub name: String,
    pub environments_removed: usize,
}

#[derive(Serialize, JsonSchema)]
pub struct VariableInfo {
    key: String,
    is_secret: bool,
}

pub fn variable_infos(db: &Connection, environment: &Environment) -> Result<Vec<VariableInfo>> {
    let mut variables = environment.variables(db)?;
    variables.sort_by(|a, b| a.key.cmp(&b.key));
    let infos = variables.into_iter().map(|v| VariableInfo {
        key: v.key,
        is_secret: v.is_secret,
    });
    Ok(infos.collect())
}

#[derive(Serialize, JsonSchema)]
pub struct EnvironmentInfo {
    id: Id,
    api_id: Id,
    name: String,
    base_url: String,
    is_active: bool,
    variables: Vec<VariableInfo>,
    created_at: Time,
}

impl EnvironmentInfo {
    pub fn new(db: &Connection, environment: &Environment) -> Result<Self> {
        Ok(EnvironmentInfo {
            id: environment.id,
            api_id: environment.api_id,
            name: environment.name.clone(),
            base_url: environment.base_url.clone(),
            is_active: environment.is_active,
            variables: variable_infos(db, environment)?,
            created_at: environment.created_at,
        })
    }

    pub fn load(db: &Connection, environment_id: Id) -> Result<Self> {
        let environment: Option<Environment> = first(db, "WHERE id = ?", [environment_id])?;
        let environment = environment
            .ok_or_else(|| crate::tool_error!("No environment with id {environment_id}"))?;
        EnvironmentInfo::new(db, &environment)
    }
}
