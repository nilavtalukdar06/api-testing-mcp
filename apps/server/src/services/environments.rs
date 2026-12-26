use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, params};
use url::Url;

use super::apis::get_api;
use super::validation::{origin, require_base_url, require_name};
use crate::bail;
use crate::compat::quoted;
use crate::db::{count, first};
use crate::error::Result;
use crate::models::{Api, Environment, Id, Variable};
use crate::schemas::Deleted;
use crate::security::encrypt_value;
use crate::tool_error;

static VARIABLE_KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_.-]*$").unwrap());

pub struct NewVariable {
    pub key: String,
    pub value: String,
    pub is_secret: bool,
}

pub fn upsert_variables(
    db: &Connection,
    environment_id: Id,
    variables: &[NewVariable],
) -> Result<()> {
    for variable in variables {
        if !VARIABLE_KEY.is_match(&variable.key) {
            bail!(
                "Invalid variable name {}: use letters, digits, '_', '.' or '-', starting with a \
                 letter or '_'",
                quoted(&variable.key)
            );
        }
    }
    for variable in variables {
        db.execute(
            "INSERT INTO environment_variables (id, environment_id, key, value_encrypted, is_secret)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (environment_id, key) DO UPDATE
             SET value_encrypted = excluded.value_encrypted, is_secret = excluded.is_secret",
            params![
                Id::new(),
                environment_id,
                variable.key,
                encrypt_value(&variable.value)?,
                variable.is_secret
            ],
        )?;
    }
    Ok(())
}

fn insert(db: &Connection, api_id: Id, name: &str, base_url: &str) -> Result<Id> {
    let id = Id::new();
    db.execute(
        "INSERT INTO environments (id, api_id, name, base_url, is_active) VALUES (?, ?, ?, ?, 0)",
        params![id, api_id, name, base_url],
    )?;
    Ok(id)
}

pub fn ensure_active_environment(db: &Connection, api: &Api) -> Result<Environment> {
    if let Some(environment) = api.active_environment(db)? {
        return Ok(environment);
    }
    let existing: Option<Environment> =
        first(db, "WHERE api_id = ? AND name = 'default'", [api.id])?;
    let id = match existing {
        Some(environment) => environment.id,
        None => insert(db, api.id, "default", &api.base_url)?,
    };
    activate(db, api.id, id)?;
    get_environment(db, api, id)
}

fn activate(db: &Connection, api_id: Id, environment_id: Id) -> Result<()> {
    db.execute(
        "UPDATE environments SET is_active = (id = ?) WHERE api_id = ?",
        params![environment_id, api_id],
    )?;
    db.execute(
        "UPDATE apis SET default_environment_id = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
        params![environment_id, api_id],
    )?;
    Ok(())
}

fn require_free_name(db: &Connection, api: &Api, name: &str, except: Option<Id>) -> Result<()> {
    let taken = count(
        db,
        "SELECT count(*) FROM environments WHERE api_id = ? AND name = ? AND id IS NOT ?",
        params![api.id, name, except],
    )?;
    if taken > 0 {
        bail!(
            "API {} already has an environment named {}",
            quoted(&api.name),
            quoted(name)
        );
    }
    Ok(())
}

pub fn register_environment(
    db: &Connection,
    api_id: Id,
    name: &str,
    base_url: &str,
    variables: &[NewVariable],
) -> Result<Id> {
    let api = get_api(db, api_id)?;
    let name = require_name(name)?;
    require_free_name(db, &api, &name, None)?;
    let id = insert(db, api_id, &name, &require_base_url(base_url)?)?;
    upsert_variables(db, id, variables)?;
    if api.default_environment_id.is_none() {
        activate(db, api_id, id)?;
    }
    Ok(id)
}

pub fn get_environment(db: &Connection, api: &Api, environment_id: Id) -> Result<Environment> {
    first(db, "WHERE id = ? AND api_id = ?", [environment_id, api.id])?.ok_or_else(|| {
        tool_error!(
            "API {} has no environment with id {environment_id}",
            quoted(&api.name)
        )
    })
}

fn same_server(a: &str, b: &str) -> bool {
    match (Url::parse(a), Url::parse(b)) {
        (Ok(a), Ok(b)) => origin(&a) == origin(&b),
        _ => false,
    }
}

pub fn update_environment(
    db: &Connection,
    api_id: Id,
    environment_id: Id,
    name: Option<&str>,
    base_url: Option<&str>,
    keep_secrets: Option<bool>,
) -> Result<bool> {
    let api = get_api(db, api_id)?;
    let environment = get_environment(db, &api, environment_id)?;
    if let Some(name) = name {
        let name = require_name(name)?;
        require_free_name(db, &api, &name, Some(environment_id))?;
        db.execute(
            "UPDATE environments SET name = ? WHERE id = ?",
            params![name, environment_id],
        )?;
    }

    let mut removed = false;
    if let Some(base_url) = base_url {
        let base_url = require_base_url(base_url)?;
        let secrets = count(
            db,
            "SELECT (SELECT count(*) FROM auth_profiles WHERE environment_id = ?1)
                  + (SELECT count(*) FROM environment_variables
                     WHERE environment_id = ?1 AND is_secret)",
            [environment_id],
        )?;
        if secrets > 0 && !same_server(&base_url, &environment.base_url) {
            match keep_secrets {
                None => bail!(
                    "{base_url} is a different server, and this environment holds credentials or \
                     secret variables. Pass keep_secrets=true to send them there, or false to \
                     delete them."
                ),
                Some(false) => {
                    db.execute(
                        "DELETE FROM auth_profiles WHERE environment_id = ?",
                        [environment_id],
                    )?;
                    db.execute(
                        "DELETE FROM environment_variables WHERE environment_id = ? AND is_secret",
                        [environment_id],
                    )?;
                    removed = true;
                }
                Some(true) => {}
            }
        }
        db.execute(
            "UPDATE environments SET base_url = ? WHERE id = ?",
            params![base_url, environment_id],
        )?;
    }
    Ok(removed)
}

pub fn delete_environment(db: &Connection, api_id: Id, environment_id: Id) -> Result<Deleted> {
    let api = get_api(db, api_id)?;
    let environment = get_environment(db, &api, environment_id)?;
    let number = |sql: &str| count(db, sql, [environment_id]);
    if api.default_environment_id == Some(environment_id)
        && count(
            db,
            "SELECT count(*) FROM environments WHERE api_id = ?",
            [api_id],
        )? > 1
    {
        bail!(
            "{} is the active environment; use switch_environment to choose another first",
            quoted(&environment.name)
        );
    }
    let running = number(
        "SELECT count(*) FROM test_executions
         WHERE environment_id = ? AND status IN ('pending', 'running')",
    )?;
    if running > 0 {
        bail!("A test execution is still running on this environment");
    }
    let also_deleted = [
        (
            "variables",
            number("SELECT count(*) FROM environment_variables WHERE environment_id = ?")?,
        ),
        (
            "test_executions",
            number("SELECT count(*) FROM test_executions WHERE environment_id = ?")?,
        ),
        (
            "baselines",
            number(
                "SELECT count(*) FROM test_baselines b JOIN test_executions e
                 ON e.id = b.execution_id WHERE e.environment_id = ?",
            )?,
        ),
    ];
    db.execute("DELETE FROM environments WHERE id = ?", [environment_id])?;
    Ok(Deleted {
        id: environment_id,
        name: environment.name,
        also_deleted: also_deleted.into_iter().collect(),
    })
}

pub fn delete_variable(db: &Connection, api_id: Id, name: &str) -> Result<Environment> {
    let environment = get_api(db, api_id)?.active_environment(db)?;
    let variable: Option<Variable> = match &environment {
        Some(environment) => first(
            db,
            "WHERE environment_id = ? AND key = ?",
            params![environment.id, name],
        )?,
        None => None,
    };
    let (Some(environment), Some(variable)) = (environment, variable) else {
        bail!(
            "The active environment has no variable named {}",
            quoted(name)
        );
    };
    db.execute(
        "DELETE FROM environment_variables WHERE id = ?",
        [variable.id],
    )?;
    Ok(environment)
}

pub fn switch_environment(db: &Connection, api_id: Id, environment_id: Id) -> Result<()> {
    let api = get_api(db, api_id)?;
    get_environment(db, &api, environment_id)?;
    activate(db, api_id, environment_id)
}
