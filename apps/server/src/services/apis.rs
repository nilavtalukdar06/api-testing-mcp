use rusqlite::{Connection, OptionalExtension, params};

use super::validation::{require_base_url, require_http_url, require_name};
use crate::bail;
use crate::compat::quoted;
use crate::db::{count, first, select};
use crate::error::Result;
use crate::models::{Api, Id};
use crate::tool_error;

const DEFAULT_WORKSPACE_SLUG: &str = "default";
const DEFAULT_PROJECT_NAME: &str = "default";

pub fn get_api(db: &Connection, api_id: Id) -> Result<Api> {
    first(db, "WHERE id = ?", [api_id])?
        .ok_or_else(|| tool_error!("No API registered with id {api_id}"))
}

fn default_project(db: &Connection) -> Result<Id> {
    let workspace: Option<Id> = db
        .query_row(
            "SELECT id FROM workspaces WHERE slug = ?",
            [DEFAULT_WORKSPACE_SLUG],
            |row| row.get(0),
        )
        .optional()?;
    let workspace = match workspace {
        Some(id) => id,
        None => {
            let id = Id::new();
            db.execute(
                "INSERT INTO workspaces (id, name, slug) VALUES (?, 'Default', ?)",
                params![id, DEFAULT_WORKSPACE_SLUG],
            )?;
            id
        }
    };

    let project: Option<Id> = db
        .query_row(
            "SELECT id FROM projects WHERE workspace_id = ? AND name = ?",
            params![workspace, DEFAULT_PROJECT_NAME],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = project {
        return Ok(id);
    }
    let id = Id::new();
    db.execute(
        "INSERT INTO projects (id, workspace_id, name) VALUES (?, ?, ?)",
        params![id, workspace, DEFAULT_PROJECT_NAME],
    )?;
    Ok(id)
}

fn require_free_name(db: &Connection, project: Id, name: &str, except: Option<Id>) -> Result<()> {
    let taken: Option<Api> = first(
        db,
        "WHERE project_id = ? AND name = ? AND id IS NOT ?",
        params![project, name, except],
    )?;
    if let Some(api) = taken {
        bail!(
            "An API named {} already exists (id {})",
            quoted(name),
            api.id
        );
    }
    Ok(())
}

pub fn register_api(
    db: &Connection,
    name: &str,
    base_url: &str,
    spec_url: Option<&str>,
) -> Result<Id> {
    let name = require_name(name)?;
    let base_url = require_base_url(base_url)?;
    let spec_url = spec_url
        .map(|url| require_http_url(url, "spec_url"))
        .transpose()?;

    let project = default_project(db)?;
    require_free_name(db, project, &name, None)?;
    let id = Id::new();
    db.execute(
        "INSERT INTO apis (id, project_id, name, base_url, spec_url) VALUES (?, ?, ?, ?, ?)",
        params![id, project, name, base_url, spec_url],
    )?;
    Ok(id)
}

#[derive(Default)]
pub struct ApiChanges {
    pub name: Option<String>,
    pub base_url: Option<String>,
    pub spec_url: Option<String>,
    pub description: Option<String>,
}

pub fn update_api(db: &Connection, api_id: Id, changes: ApiChanges) -> Result<()> {
    let mut api = get_api(db, api_id)?;
    if let Some(name) = changes.name {
        api.name = require_name(&name)?;
        require_free_name(db, api.project_id, &api.name, Some(api.id))?;
    }
    if let Some(base_url) = changes.base_url {
        api.base_url = require_base_url(&base_url)?;
    }
    if let Some(spec_url) = changes.spec_url {
        api.spec_url = Some(require_http_url(&spec_url, "spec_url")?);
    }
    if changes.description.is_some() {
        api.description = changes.description;
    }
    db.execute(
        "UPDATE apis SET name = ?, base_url = ?, spec_url = ?, description = ?,
         updated_at = CURRENT_TIMESTAMP WHERE id = ?",
        params![
            api.name,
            api.base_url,
            api.spec_url,
            api.description,
            api.id
        ],
    )?;
    Ok(())
}

pub fn unregister_api(db: &Connection, api_id: Id) -> Result<(String, usize)> {
    let api = get_api(db, api_id)?;
    let environments = count(
        db,
        "SELECT count(*) FROM environments WHERE api_id = ?",
        [api_id],
    )?;
    db.execute("DELETE FROM apis WHERE id = ?", [api_id])?;
    Ok((api.name, environments as usize))
}

pub fn list_apis(db: &Connection) -> Result<Vec<Api>> {
    select(db, "ORDER BY name", [])
}
