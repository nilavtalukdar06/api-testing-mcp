"""Initial schema.

Tables that exist are left alone, because databases made before migrations were
introduced already have some or all of them.
"""

import sqlalchemy as sa
from alembic import op
revision = '0001'
down_revision = None
branch_labels = None
depends_on = None


def upgrade() -> None:
    op.create_table('examples',
    sa.Column('id', sa.Integer(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('created_at', sa.DateTime(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_examples_name', 'examples', ['name'], unique=False, if_not_exists=True)

    op.create_table('workspaces',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('slug', sa.String(), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.Column('updated_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.PrimaryKeyConstraint('id'),
    sa.UniqueConstraint('slug'),
    if_not_exists=True)
    op.create_table('projects',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('workspace_id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('description', sa.Text(), nullable=True),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['workspace_id'], ['workspaces.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_projects_workspace_id', 'projects', ['workspace_id'], unique=False, if_not_exists=True)

    op.create_table('apis',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('project_id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('description', sa.Text(), nullable=True),
    sa.Column('base_url', sa.Text(), nullable=False),
    sa.Column('spec_url', sa.Text(), nullable=True),
    sa.Column('default_environment_id', sa.Uuid(), nullable=True),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.Column('updated_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['default_environment_id'], ['environments.id'], name='fk_apis_default_environment_id', ondelete='SET NULL', use_alter=True),
    sa.ForeignKeyConstraint(['project_id'], ['projects.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_apis_project_id', 'apis', ['project_id'], unique=False, if_not_exists=True)

    op.create_table('api_specs',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('api_id', sa.Uuid(), nullable=False),
    sa.Column('version', sa.String(), nullable=False),
    sa.Column('source_url', sa.Text(), nullable=True),
    sa.Column('spec_document', sa.JSON(), nullable=False),
    sa.Column('content_hash', sa.String(), nullable=False),
    sa.Column('discovered_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['api_id'], ['apis.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_api_specs_api_id', 'api_specs', ['api_id', 'content_hash'], unique=False, if_not_exists=True)

    op.create_table('environments',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('api_id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('base_url', sa.Text(), nullable=False),
    sa.Column('is_active', sa.Boolean(), server_default=sa.text('1'), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['api_id'], ['apis.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    sa.UniqueConstraint('api_id', 'name'),
    if_not_exists=True)
    op.create_table('test_suites',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('api_id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('description', sa.Text(), nullable=True),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.Column('updated_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['api_id'], ['apis.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_test_suites_api_id', 'test_suites', ['api_id'], unique=False, if_not_exists=True)

    op.create_table('auth_profiles',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('api_id', sa.Uuid(), nullable=False),
    sa.Column('environment_id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('auth_type', sa.String(), nullable=False),
    sa.Column('configuration', sa.JSON(), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.CheckConstraint("auth_type IN ('bearer', 'api_key', 'basic', 'oauth2')", name='ck_auth_profiles_auth_type'),
    sa.ForeignKeyConstraint(['api_id'], ['apis.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['environment_id'], ['environments.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_auth_profiles_api_id', 'auth_profiles', ['api_id'], unique=False, if_not_exists=True)
    op.create_index('ix_auth_profiles_environment_id', 'auth_profiles', ['environment_id'], unique=False, if_not_exists=True)

    op.create_table('endpoints',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('api_spec_id', sa.Uuid(), nullable=False),
    sa.Column('method', sa.String(), nullable=False),
    sa.Column('path', sa.Text(), nullable=False),
    sa.Column('operation_id', sa.String(), nullable=True),
    sa.Column('summary', sa.Text(), nullable=True),
    sa.Column('request_schema', sa.JSON(), nullable=True),
    sa.Column('response_schema', sa.JSON(), nullable=True),
    sa.Column('security_scheme', sa.JSON(), nullable=True),
    sa.Column('tags', sa.JSON(), nullable=True),
    sa.ForeignKeyConstraint(['api_spec_id'], ['api_specs.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    sa.UniqueConstraint('api_spec_id', 'method', 'path'),
    if_not_exists=True)
    op.create_table('environment_variables',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('environment_id', sa.Uuid(), nullable=False),
    sa.Column('key', sa.String(), nullable=False),
    sa.Column('value_encrypted', sa.Text(), nullable=False),
    sa.Column('is_secret', sa.Boolean(), server_default=sa.text('1'), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['environment_id'], ['environments.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    sa.UniqueConstraint('environment_id', 'key'),
    if_not_exists=True)
    op.create_table('request_executions',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('api_id', sa.Uuid(), nullable=True),
    sa.Column('environment_id', sa.Uuid(), nullable=True),
    sa.Column('method', sa.String(), nullable=False),
    sa.Column('url', sa.Text(), nullable=False),
    sa.Column('status_code', sa.Integer(), nullable=True),
    sa.Column('duration_ms', sa.Integer(), nullable=True),
    sa.Column('error_message', sa.Text(), nullable=True),
    sa.Column('payload_encrypted', sa.Text(), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['api_id'], ['apis.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['environment_id'], ['environments.id'], ondelete='SET NULL'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_request_executions_api_id', 'request_executions', ['api_id'], unique=False, if_not_exists=True)
    op.create_index('ix_request_executions_environment_id', 'request_executions', ['environment_id'], unique=False, if_not_exists=True)

    op.create_table('test_executions',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('suite_id', sa.Uuid(), nullable=False),
    sa.Column('environment_id', sa.Uuid(), nullable=False),
    sa.Column('status', sa.String(), server_default='pending', nullable=False),
    sa.Column('trigger_source', sa.String(), nullable=False),
    sa.Column('total_tests', sa.Integer(), server_default=sa.text('0'), nullable=False),
    sa.Column('passed_tests', sa.Integer(), server_default=sa.text('0'), nullable=False),
    sa.Column('failed_tests', sa.Integer(), server_default=sa.text('0'), nullable=False),
    sa.Column('started_at', sa.TIMESTAMP(), nullable=True),
    sa.Column('completed_at', sa.TIMESTAMP(), nullable=True),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.CheckConstraint("status IN ('pending', 'running', 'completed', 'failed', 'cancelled')", name='ck_test_executions_status'),
    sa.CheckConstraint("trigger_source IN ('mcp', 'manual', 'scheduled')", name='ck_test_executions_trigger_source'),
    sa.ForeignKeyConstraint(['environment_id'], ['environments.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['suite_id'], ['test_suites.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_test_executions_environment_id', 'test_executions', ['environment_id'], unique=False, if_not_exists=True)
    op.create_index('ix_test_executions_suite_id', 'test_executions', ['suite_id'], unique=False, if_not_exists=True)

    op.create_table('execution_artifacts',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('execution_id', sa.Uuid(), nullable=False),
    sa.Column('artifact_type', sa.String(), nullable=False),
    sa.Column('storage_path', sa.Text(), nullable=False),
    sa.Column('metadata', sa.JSON(), nullable=True),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.CheckConstraint("artifact_type IN ('junit', 'json', 'postman', 'report')", name='ck_execution_artifacts_artifact_type'),
    sa.ForeignKeyConstraint(['execution_id'], ['test_executions.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_execution_artifacts_execution_id', 'execution_artifacts', ['execution_id'], unique=False, if_not_exists=True)

    op.create_table('test_baselines',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('suite_id', sa.Uuid(), nullable=False),
    sa.Column('execution_id', sa.Uuid(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['execution_id'], ['test_executions.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['suite_id'], ['test_suites.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_test_baselines_execution_id', 'test_baselines', ['execution_id'], unique=False, if_not_exists=True)
    op.create_index('ix_test_baselines_suite_id', 'test_baselines', ['suite_id'], unique=False, if_not_exists=True)

    op.create_table('test_cases',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('suite_id', sa.Uuid(), nullable=False),
    sa.Column('endpoint_id', sa.Uuid(), nullable=True),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('description', sa.Text(), nullable=True),
    sa.Column('test_type', sa.String(), nullable=False),
    sa.Column('priority', sa.String(), server_default='medium', nullable=False),
    sa.Column('execution_order', sa.Integer(), server_default=sa.text('0'), nullable=False),
    sa.Column('is_enabled', sa.Boolean(), server_default=sa.text('1'), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.CheckConstraint("priority IN ('low', 'medium', 'high', 'critical')", name='ck_test_cases_priority'),
    sa.CheckConstraint("test_type IN ('happy_path', 'edge_case', 'security')", name='ck_test_cases_test_type'),
    sa.ForeignKeyConstraint(['endpoint_id'], ['endpoints.id'], ondelete='SET NULL'),
    sa.ForeignKeyConstraint(['suite_id'], ['test_suites.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_test_cases_endpoint_id', 'test_cases', ['endpoint_id'], unique=False, if_not_exists=True)
    op.create_index('ix_test_cases_suite_id', 'test_cases', ['suite_id'], unique=False, if_not_exists=True)

    op.create_table('baseline_results',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('baseline_id', sa.Uuid(), nullable=False),
    sa.Column('test_case_id', sa.Uuid(), nullable=False),
    sa.Column('response_hash', sa.String(), nullable=False),
    sa.Column('status_code', sa.Integer(), nullable=False),
    sa.Column('response_snapshot', sa.JSON(), nullable=True),
    sa.ForeignKeyConstraint(['baseline_id'], ['test_baselines.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['test_case_id'], ['test_cases.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_baseline_results_baseline_id', 'baseline_results', ['baseline_id'], unique=False, if_not_exists=True)
    op.create_index('ix_baseline_results_test_case_id', 'baseline_results', ['test_case_id'], unique=False, if_not_exists=True)

    op.create_table('regression_results',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('execution_id', sa.Uuid(), nullable=False),
    sa.Column('baseline_id', sa.Uuid(), nullable=False),
    sa.Column('test_case_id', sa.Uuid(), nullable=False),
    sa.Column('regression_type', sa.String(), nullable=False),
    sa.Column('expected_data', sa.JSON(), nullable=True),
    sa.Column('actual_data', sa.JSON(), nullable=True),
    sa.Column('severity', sa.String(), nullable=False),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.CheckConstraint("regression_type IN ('status_change', 'schema_change', 'behavior_change')", name='ck_regression_results_regression_type'),
    sa.CheckConstraint("severity IN ('low', 'medium', 'high', 'critical')", name='ck_regression_results_severity'),
    sa.ForeignKeyConstraint(['baseline_id'], ['test_baselines.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['execution_id'], ['test_executions.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['test_case_id'], ['test_cases.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_regression_results_baseline_id', 'regression_results', ['baseline_id'], unique=False, if_not_exists=True)
    op.create_index('ix_regression_results_execution_id', 'regression_results', ['execution_id'], unique=False, if_not_exists=True)
    op.create_index('ix_regression_results_test_case_id', 'regression_results', ['test_case_id'], unique=False, if_not_exists=True)

    op.create_table('test_steps',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('test_case_id', sa.Uuid(), nullable=False),
    sa.Column('endpoint_id', sa.Uuid(), nullable=True),
    sa.Column('step_order', sa.Integer(), nullable=False),
    sa.Column('name', sa.String(), nullable=False),
    sa.Column('request_config', sa.JSON(), nullable=False),
    sa.Column('extract_variables', sa.JSON(), nullable=True),
    sa.Column('timeout_ms', sa.Integer(), nullable=True),
    sa.ForeignKeyConstraint(['endpoint_id'], ['endpoints.id'], ondelete='SET NULL'),
    sa.ForeignKeyConstraint(['test_case_id'], ['test_cases.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_test_steps_endpoint_id', 'test_steps', ['endpoint_id'], unique=False, if_not_exists=True)
    op.create_index('ix_test_steps_test_case_id', 'test_steps', ['test_case_id', 'step_order'], unique=False, if_not_exists=True)

    op.create_table('assertions',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('test_case_id', sa.Uuid(), nullable=False),
    sa.Column('test_step_id', sa.Uuid(), nullable=True),
    sa.Column('field', sa.String(), nullable=False),
    sa.Column('operator', sa.String(), nullable=False),
    sa.Column('expected_value', sa.JSON(), nullable=True),
    sa.Column('created_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.ForeignKeyConstraint(['test_case_id'], ['test_cases.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['test_step_id'], ['test_steps.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_assertions_test_case_id', 'assertions', ['test_case_id'], unique=False, if_not_exists=True)
    op.create_index('ix_assertions_test_step_id', 'assertions', ['test_step_id'], unique=False, if_not_exists=True)

    op.create_table('step_results',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('execution_id', sa.Uuid(), nullable=False),
    sa.Column('test_case_id', sa.Uuid(), nullable=False),
    sa.Column('test_step_id', sa.Uuid(), nullable=False),
    sa.Column('status', sa.String(), nullable=False),
    sa.Column('request_data', sa.JSON(), nullable=True),
    sa.Column('response_data', sa.JSON(), nullable=True),
    sa.Column('actual_status_code', sa.Integer(), nullable=True),
    sa.Column('duration_ms', sa.Integer(), nullable=True),
    sa.Column('error_message', sa.Text(), nullable=True),
    sa.Column('executed_at', sa.TIMESTAMP(), server_default=sa.text('(CURRENT_TIMESTAMP)'), nullable=False),
    sa.CheckConstraint("status IN ('passed', 'failed', 'skipped')", name='ck_step_results_status'),
    sa.ForeignKeyConstraint(['execution_id'], ['test_executions.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['test_case_id'], ['test_cases.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['test_step_id'], ['test_steps.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_step_results_execution_id', 'step_results', ['execution_id'], unique=False, if_not_exists=True)
    op.create_index('ix_step_results_test_case_id', 'step_results', ['test_case_id'], unique=False, if_not_exists=True)
    op.create_index('ix_step_results_test_step_id', 'step_results', ['test_step_id'], unique=False, if_not_exists=True)

    op.create_table('assertion_results',
    sa.Column('id', sa.Uuid(), nullable=False),
    sa.Column('step_result_id', sa.Uuid(), nullable=False),
    sa.Column('assertion_id', sa.Uuid(), nullable=False),
    sa.Column('status', sa.String(), nullable=False),
    sa.Column('actual_value', sa.JSON(), nullable=True),
    sa.Column('expected_value', sa.JSON(), nullable=True),
    sa.Column('error_message', sa.Text(), nullable=True),
    sa.CheckConstraint("status IN ('passed', 'failed')", name='ck_assertion_results_status'),
    sa.ForeignKeyConstraint(['assertion_id'], ['assertions.id'], ondelete='CASCADE'),
    sa.ForeignKeyConstraint(['step_result_id'], ['step_results.id'], ondelete='CASCADE'),
    sa.PrimaryKeyConstraint('id'),
    if_not_exists=True)
    op.create_index('ix_assertion_results_assertion_id', 'assertion_results', ['assertion_id'], unique=False, if_not_exists=True)
    op.create_index('ix_assertion_results_step_result_id', 'assertion_results', ['step_result_id'], unique=False, if_not_exists=True)


def downgrade() -> None:
    raise NotImplementedError("Delete the database instead")
