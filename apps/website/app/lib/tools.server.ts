import toolsJson from "../../../server/tests/data/tools.json";

type Schema = {
  type?: string | string[];
  description?: string;
  enum?: unknown[];
  default?: unknown;
  minimum?: number;
  maximum?: number;
  $ref?: string;
  anyOf?: Schema[];
  items?: Schema | boolean;
  properties?: Record<string, Schema | boolean>;
  required?: string[];
  additionalProperties?: Schema | boolean;
  $defs?: Record<string, Schema>;
};

type ToolDefinition = {
  name: string;
  description: string;
  inputSchema: Schema;
  outputSchema: Schema;
  annotations?: {
    readOnlyHint?: boolean;
    destructiveHint?: boolean;
    openWorldHint?: boolean;
  };
};

export type Field = {
  name: string;
  depth: number;
  type: string;
  required: boolean;
  description: string;
  options: string[];
  default?: string;
};

export type Effect =
  | "Read only"
  | "Sends requests"
  | "Uses the network"
  | "Destructive"
  | "Writes";

export type Tool = {
  name: string;
  description: string;
  effect: Effect;
  parameters: Field[];
  result: Field[];
};

export type ToolArea = {
  slug: string;
  title: string;
  description: string;
  tools: Tool[];
};

const definitions = toolsJson as unknown as ToolDefinition[];
const MAX_DEPTH = 3;

const areas = [
  {
    slug: "apis",
    title: "APIs & Environments",
    description:
      "Register the backends to test and the environments they run in.",
    tools:
      "register_api update_api unregister_api list_apis get_api_details register_environment update_environment switch_environment delete_environment",
  },
  {
    slug: "discovery",
    title: "Discovery",
    description: "Read an API's OpenAPI document and look at its endpoints.",
    tools:
      "discover_api refresh_api_schema list_endpoints inspect_endpoint get_api_schema",
  },
  {
    slug: "requests",
    title: "Requests",
    description:
      "Send single requests, and manage the credentials and variables they use.",
    tools:
      "execute_request execute_batch_requests configure_auth set_request_variables delete_request_variable extract_response_variables get_execution_details",
  },
  {
    slug: "writing-tests",
    title: "Writing Tests",
    description:
      "Generate test cases, save them as suites and see what is not covered.",
    tools:
      "generate_test_cases generate_edge_cases generate_security_tests generate_workflow_tests save_test_suite add_test_cases list_test_suites get_test_case update_test_case delete_test_suite get_test_coverage",
  },
  {
    slug: "running-tests",
    title: "Running Tests",
    description: "Run suites and single cases, and look up past runs.",
    tools:
      "run_test_suite run_test_case run_test_scenario rerun_failed_tests stop_test_execution get_test_results list_test_executions clear_history",
  },
  {
    slug: "validation",
    title: "Validation",
    description:
      "Check one response against a schema, assertions, another response or the spec.",
    tools:
      "validate_response_schema assert_response compare_responses validate_api_contract",
  },
  {
    slug: "analysis",
    title: "Analysis",
    description: "Explain failures, keep baselines and find regressions.",
    tools:
      "analyze_failure get_failure_details create_baseline delete_baseline detect_regressions generate_test_report",
  },
  {
    slug: "export",
    title: "Export",
    description: "Take suites and results to Postman and CI.",
    tools: "export_postman_collection export_test_results get_test_summary",
  },
];

function effectOf({ annotations = {} }: ToolDefinition): Effect {
  if (annotations.readOnlyHint) return "Read only";
  if (annotations.openWorldHint) {
    return annotations.destructiveHint ? "Sends requests" : "Uses the network";
  }
  return annotations.destructiveHint ? "Destructive" : "Writes";
}

function resolve(schema: Schema | boolean, root: Schema): Schema {
  if (typeof schema === "boolean") return {};
  if (schema.$ref) {
    const target = root.$defs?.[schema.$ref.replace("#/$defs/", "")] ?? {};
    return {
      ...resolve(target, root),
      ...(schema.description && { description: schema.description }),
    };
  }
  const options = schema.anyOf?.filter((option) => option.type !== "null");
  if (options?.length === 1) {
    return {
      ...resolve(options[0], root),
      ...(schema.description && { description: schema.description }),
    };
  }
  return schema;
}

function typeOf(input: Schema | boolean, root: Schema): string {
  const schema = resolve(input, root);
  if (schema.anyOf) {
    const types = schema.anyOf.map((option) => typeOf(option, root));
    return [...new Set(types)].filter((type) => type !== "null").join(" | ");
  }
  const types = [schema.type ?? "any"].flat().filter((type) => type !== "null");
  return types
    .map((type) => {
      if (type !== "array") return type;
      const item = schema.items ? typeOf(schema.items, root) : "any";
      return item.includes(" | ") ? `(${item})[]` : `${item}[]`;
    })
    .join(" | ");
}

function nested(schema: Schema, root: Schema): Schema | undefined {
  if (schema.properties) return schema;
  if (schema.items) return nested(resolve(schema.items, root), root);
  return schema.anyOf
    ?.map((option) => nested(resolve(option, root), root))
    .find((found) => found !== undefined);
}

function fieldsOf(
  schema: Schema,
  root: Schema,
  maxDepth: number,
  depth = 0,
): Field[] {
  return Object.entries(schema.properties ?? {}).flatMap(([name, value]) => {
    const field = resolve(value, root);
    const own = typeof value === "boolean" ? {} : value;
    const item = field.items ? resolve(field.items, root) : undefined;
    const options = (field.enum ?? item?.enum ?? []).filter(
      (option) => option !== null,
    );
    const fallback = own.default ?? field.default;
    const range =
      field.minimum !== undefined && field.maximum !== undefined
        ? `From ${field.minimum} to ${field.maximum}.`
        : "";
    const row: Field = {
      name,
      depth,
      type: typeOf(value, root),
      required: schema.required?.includes(name) ?? false,
      description: [field.description, range]
        .filter(Boolean)
        .join(". ")
        .replace("..", "."),
      options: options.map(String),
      ...(fallback !== undefined &&
        fallback !== null && { default: JSON.stringify(fallback) }),
    };
    const child = depth + 1 < maxDepth ? nested(field, root) : undefined;
    return [row, ...(child ? fieldsOf(child, root, maxDepth, depth + 1) : [])];
  });
}

const byName = new Map(definitions.map((tool) => [tool.name, tool]));

export const toolAreas: ToolArea[] = areas.map((area) => ({
  ...area,
  tools: area.tools.split(" ").map((name) => {
    const tool = byName.get(name);
    if (!tool) throw new Error(`tools.json has no tool called ${name}`);
    byName.delete(name);
    return {
      name,
      description: tool.description,
      effect: effectOf(tool),
      parameters: fieldsOf(tool.inputSchema, tool.inputSchema, MAX_DEPTH),
      result: fieldsOf(tool.outputSchema, tool.outputSchema, 1),
    };
  }),
}));

if (byName.size > 0) {
  throw new Error(
    `Add these tools to an area: ${[...byName.keys()].join(", ")}`,
  );
}

export const toolCount = definitions.length;

export function toolAreaMarkdown(area: ToolArea): string {
  const cell = (text: string) => text.replaceAll("|", "\\|");
  const table = (fields: Field[]) =>
    [
      "| Name | Type | Required | Description |",
      "| --- | --- | --- | --- |",
      ...fields.map((field) => {
        const notes = [
          field.description,
          field.options.length > 0 && `One of: ${field.options.join(", ")}.`,
          field.default !== undefined && `Default: ${field.default}.`,
        ];
        const name = `${"&nbsp;&nbsp;".repeat(field.depth)}\`${field.name}\``;
        return `| ${name} | ${cell(field.type)} | ${field.required ? "yes" : "no"} | ${cell(notes.filter(Boolean).join(" "))} |`;
      }),
    ].join("\n");
  return area.tools
    .map((tool) =>
      [
        `## ${tool.name}`,
        tool.description,
        `Effect: ${tool.effect}.`,
        tool.parameters.length > 0
          ? `### Parameters\n\n${table(tool.parameters)}`
          : "No parameters.",
      ].join("\n\n"),
    )
    .join("\n\n");
}
