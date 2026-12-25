CREATE TABLE IF NOT EXISTS api_specs (
    id CHAR(32) NOT NULL,
    api_id CHAR(32) NOT NULL,
    version VARCHAR NOT NULL,
    source_url TEXT,
    spec_document JSON NOT NULL,
    content_hash VARCHAR NOT NULL,
    discovered_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(api_id) REFERENCES apis (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS apis (
    id CHAR(32) NOT NULL,
    project_id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    description TEXT,
    base_url TEXT NOT NULL,
    spec_url TEXT,
    default_environment_id CHAR(32),
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    updated_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT fk_apis_default_environment_id FOREIGN KEY(default_environment_id) REFERENCES environments (id) ON DELETE SET NULL,
    FOREIGN KEY(project_id) REFERENCES projects (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS assertion_results (
    id CHAR(32) NOT NULL,
    step_result_id CHAR(32) NOT NULL,
    assertion_id CHAR(32) NOT NULL,
    status VARCHAR NOT NULL,
    actual_value JSON,
    expected_value JSON,
    error_message TEXT,
    PRIMARY KEY (id),
    CONSTRAINT ck_assertion_results_status CHECK (status IN ('passed', 'failed')),
    FOREIGN KEY(assertion_id) REFERENCES assertions (id) ON DELETE CASCADE,
    FOREIGN KEY(step_result_id) REFERENCES step_results (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS assertions (
    id CHAR(32) NOT NULL,
    test_case_id CHAR(32) NOT NULL,
    test_step_id CHAR(32),
    field VARCHAR NOT NULL,
    operator VARCHAR NOT NULL,
    expected_value JSON,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(test_case_id) REFERENCES test_cases (id) ON DELETE CASCADE,
    FOREIGN KEY(test_step_id) REFERENCES test_steps (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS auth_profiles (
    id CHAR(32) NOT NULL,
    api_id CHAR(32) NOT NULL,
    environment_id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    auth_type VARCHAR NOT NULL,
    configuration JSON NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_auth_profiles_auth_type CHECK (auth_type IN ('bearer', 'api_key', 'basic', 'oauth2')),
    FOREIGN KEY(api_id) REFERENCES apis (id) ON DELETE CASCADE,
    FOREIGN KEY(environment_id) REFERENCES environments (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS baseline_results (
    id CHAR(32) NOT NULL,
    baseline_id CHAR(32) NOT NULL,
    test_case_id CHAR(32) NOT NULL,
    response_hash VARCHAR NOT NULL,
    status_code INTEGER NOT NULL,
    response_snapshot JSON,
    PRIMARY KEY (id),
    FOREIGN KEY(baseline_id) REFERENCES test_baselines (id) ON DELETE CASCADE,
    FOREIGN KEY(test_case_id) REFERENCES test_cases (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS endpoints (
    id CHAR(32) NOT NULL,
    api_spec_id CHAR(32) NOT NULL,
    method VARCHAR NOT NULL,
    path TEXT NOT NULL,
    operation_id VARCHAR,
    summary TEXT,
    request_schema JSON,
    response_schema JSON,
    security_scheme JSON,
    tags JSON,
    PRIMARY KEY (id),
    FOREIGN KEY(api_spec_id) REFERENCES api_specs (id) ON DELETE CASCADE,
    UNIQUE (api_spec_id, method, path)
);

CREATE TABLE IF NOT EXISTS environment_variables (
    id CHAR(32) NOT NULL,
    environment_id CHAR(32) NOT NULL,
    "key" VARCHAR NOT NULL,
    value_encrypted TEXT NOT NULL,
    is_secret BOOLEAN DEFAULT 1 NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(environment_id) REFERENCES environments (id) ON DELETE CASCADE,
    UNIQUE (environment_id, "key")
);

CREATE TABLE IF NOT EXISTS environments (
    id CHAR(32) NOT NULL,
    api_id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    base_url TEXT NOT NULL,
    is_active BOOLEAN DEFAULT 1 NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(api_id) REFERENCES apis (id) ON DELETE CASCADE,
    UNIQUE (api_id, name)
);

CREATE TABLE IF NOT EXISTS execution_artifacts (
    id CHAR(32) NOT NULL,
    execution_id CHAR(32) NOT NULL,
    artifact_type VARCHAR NOT NULL,
    storage_path TEXT NOT NULL,
    metadata JSON,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_execution_artifacts_artifact_type CHECK (artifact_type IN ('junit', 'json', 'postman', 'report')),
    FOREIGN KEY(execution_id) REFERENCES test_executions (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS projects (
    id CHAR(32) NOT NULL,
    workspace_id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    description TEXT,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(workspace_id) REFERENCES workspaces (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS regression_results (
    id CHAR(32) NOT NULL,
    execution_id CHAR(32) NOT NULL,
    baseline_id CHAR(32) NOT NULL,
    test_case_id CHAR(32) NOT NULL,
    regression_type VARCHAR NOT NULL,
    expected_data JSON,
    actual_data JSON,
    severity VARCHAR NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_regression_results_regression_type CHECK (regression_type IN ('status_change', 'schema_change', 'behavior_change')),
    CONSTRAINT ck_regression_results_severity CHECK (severity IN ('low', 'medium', 'high', 'critical')),
    FOREIGN KEY(baseline_id) REFERENCES test_baselines (id) ON DELETE CASCADE,
    FOREIGN KEY(execution_id) REFERENCES test_executions (id) ON DELETE CASCADE,
    FOREIGN KEY(test_case_id) REFERENCES test_cases (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS request_executions (
    id CHAR(32) NOT NULL,
    api_id CHAR(32),
    environment_id CHAR(32),
    method VARCHAR NOT NULL,
    url TEXT NOT NULL,
    status_code INTEGER,
    duration_ms INTEGER,
    error_message TEXT,
    payload_encrypted TEXT NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(api_id) REFERENCES apis (id) ON DELETE CASCADE,
    FOREIGN KEY(environment_id) REFERENCES environments (id) ON DELETE SET NULL
);

CREATE TABLE IF NOT EXISTS step_results (
    id CHAR(32) NOT NULL,
    execution_id CHAR(32) NOT NULL,
    test_case_id CHAR(32) NOT NULL,
    test_step_id CHAR(32) NOT NULL,
    status VARCHAR NOT NULL,
    request_data JSON,
    response_data JSON,
    actual_status_code INTEGER,
    duration_ms INTEGER,
    error_message TEXT,
    executed_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_step_results_status CHECK (status IN ('passed', 'failed', 'skipped')),
    FOREIGN KEY(execution_id) REFERENCES test_executions (id) ON DELETE CASCADE,
    FOREIGN KEY(test_case_id) REFERENCES test_cases (id) ON DELETE CASCADE,
    FOREIGN KEY(test_step_id) REFERENCES test_steps (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS test_baselines (
    id CHAR(32) NOT NULL,
    suite_id CHAR(32) NOT NULL,
    execution_id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(execution_id) REFERENCES test_executions (id) ON DELETE CASCADE,
    FOREIGN KEY(suite_id) REFERENCES test_suites (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS test_cases (
    id CHAR(32) NOT NULL,
    suite_id CHAR(32) NOT NULL,
    endpoint_id CHAR(32),
    name VARCHAR NOT NULL,
    description TEXT,
    test_type VARCHAR NOT NULL,
    priority VARCHAR DEFAULT 'medium' NOT NULL,
    execution_order INTEGER DEFAULT 0 NOT NULL,
    is_enabled BOOLEAN DEFAULT 1 NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_test_cases_priority CHECK (priority IN ('low', 'medium', 'high', 'critical')),
    CONSTRAINT ck_test_cases_test_type CHECK (test_type IN ('happy_path', 'edge_case', 'security')),
    FOREIGN KEY(endpoint_id) REFERENCES endpoints (id) ON DELETE SET NULL,
    FOREIGN KEY(suite_id) REFERENCES test_suites (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS test_executions (
    id CHAR(32) NOT NULL,
    suite_id CHAR(32) NOT NULL,
    environment_id CHAR(32) NOT NULL,
    status VARCHAR DEFAULT 'pending' NOT NULL,
    trigger_source VARCHAR NOT NULL,
    total_tests INTEGER DEFAULT 0 NOT NULL,
    passed_tests INTEGER DEFAULT 0 NOT NULL,
    failed_tests INTEGER DEFAULT 0 NOT NULL,
    started_at TIMESTAMP,
    completed_at TIMESTAMP,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT ck_test_executions_status CHECK (status IN ('pending', 'running', 'completed', 'failed', 'cancelled')),
    CONSTRAINT ck_test_executions_trigger_source CHECK (trigger_source IN ('mcp', 'manual', 'scheduled')),
    FOREIGN KEY(environment_id) REFERENCES environments (id) ON DELETE CASCADE,
    FOREIGN KEY(suite_id) REFERENCES test_suites (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS test_steps (
    id CHAR(32) NOT NULL,
    test_case_id CHAR(32) NOT NULL,
    endpoint_id CHAR(32),
    step_order INTEGER NOT NULL,
    name VARCHAR NOT NULL,
    request_config JSON NOT NULL,
    extract_variables JSON,
    timeout_ms INTEGER,
    PRIMARY KEY (id),
    FOREIGN KEY(endpoint_id) REFERENCES endpoints (id) ON DELETE SET NULL,
    FOREIGN KEY(test_case_id) REFERENCES test_cases (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS test_suites (
    id CHAR(32) NOT NULL,
    api_id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    description TEXT,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    updated_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    FOREIGN KEY(api_id) REFERENCES apis (id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS workspaces (
    id CHAR(32) NOT NULL,
    name VARCHAR NOT NULL,
    slug VARCHAR NOT NULL,
    created_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    updated_at TIMESTAMP DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id),
    UNIQUE (slug)
);

CREATE INDEX IF NOT EXISTS ix_api_specs_api_id ON api_specs (api_id, content_hash);

CREATE INDEX IF NOT EXISTS ix_apis_project_id ON apis (project_id);

CREATE INDEX IF NOT EXISTS ix_assertion_results_assertion_id ON assertion_results (assertion_id);

CREATE INDEX IF NOT EXISTS ix_assertion_results_step_result_id ON assertion_results (step_result_id);

CREATE INDEX IF NOT EXISTS ix_assertions_test_case_id ON assertions (test_case_id);

CREATE INDEX IF NOT EXISTS ix_assertions_test_step_id ON assertions (test_step_id);

CREATE INDEX IF NOT EXISTS ix_auth_profiles_api_id ON auth_profiles (api_id);

CREATE INDEX IF NOT EXISTS ix_auth_profiles_environment_id ON auth_profiles (environment_id);

CREATE INDEX IF NOT EXISTS ix_baseline_results_baseline_id ON baseline_results (baseline_id);

CREATE INDEX IF NOT EXISTS ix_baseline_results_test_case_id ON baseline_results (test_case_id);

CREATE INDEX IF NOT EXISTS ix_execution_artifacts_execution_id ON execution_artifacts (execution_id);

CREATE INDEX IF NOT EXISTS ix_projects_workspace_id ON projects (workspace_id);

CREATE INDEX IF NOT EXISTS ix_regression_results_baseline_id ON regression_results (baseline_id);

CREATE INDEX IF NOT EXISTS ix_regression_results_execution_id ON regression_results (execution_id);

CREATE INDEX IF NOT EXISTS ix_regression_results_test_case_id ON regression_results (test_case_id);

CREATE INDEX IF NOT EXISTS ix_request_executions_api_id ON request_executions (api_id);

CREATE INDEX IF NOT EXISTS ix_request_executions_environment_id ON request_executions (environment_id);

CREATE INDEX IF NOT EXISTS ix_step_results_execution_id ON step_results (execution_id);

CREATE INDEX IF NOT EXISTS ix_step_results_test_case_id ON step_results (test_case_id);

CREATE INDEX IF NOT EXISTS ix_step_results_test_step_id ON step_results (test_step_id);

CREATE INDEX IF NOT EXISTS ix_test_baselines_execution_id ON test_baselines (execution_id);

CREATE INDEX IF NOT EXISTS ix_test_baselines_suite_id ON test_baselines (suite_id);

CREATE INDEX IF NOT EXISTS ix_test_cases_endpoint_id ON test_cases (endpoint_id);

CREATE INDEX IF NOT EXISTS ix_test_cases_suite_id ON test_cases (suite_id);

CREATE INDEX IF NOT EXISTS ix_test_executions_environment_id ON test_executions (environment_id);

CREATE INDEX IF NOT EXISTS ix_test_executions_suite_id ON test_executions (suite_id);

CREATE INDEX IF NOT EXISTS ix_test_steps_endpoint_id ON test_steps (endpoint_id);

CREATE INDEX IF NOT EXISTS ix_test_steps_test_case_id ON test_steps (test_case_id, step_order);

CREATE INDEX IF NOT EXISTS ix_test_suites_api_id ON test_suites (api_id);

CREATE TABLE IF NOT EXISTS examples (
    id INTEGER NOT NULL,
    name VARCHAR NOT NULL,
    created_at DATETIME DEFAULT (CURRENT_TIMESTAMP) NOT NULL,
    PRIMARY KEY (id)
);
