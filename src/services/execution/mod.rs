pub mod auth;
pub mod extraction;
pub mod prepare;
pub mod records;
pub mod redaction;
pub mod runner;
pub mod send;
pub mod templating;

use std::collections::{BTreeSet, HashMap};

pub type Variables = HashMap<String, String>;

pub type Secrets = BTreeSet<String>;
