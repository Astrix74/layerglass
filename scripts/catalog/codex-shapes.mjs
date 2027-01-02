// Generates the type and allowed values for each `config.toml` key from the Codex configuration schema and Rust source.
// Writes them as `Shape` constants for the core.
//
// The schema specifies types and enum values. It treats all unknown keys as errors, though the program usually ignores
// them. The generator reads the source to identify tables that actually reject unknown keys, aliases for older
// spellings, numbers that must be nonzero, and flattened tables.

import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

import { toolPage, verifiedVersion } from "./pages.mjs";

/** The generated file relative to the repository root. */
export const SHAPES = "crates/layerglass-core/src/tools/codex/config/values/shapes.rs";

/**
 * Source files that define configuration types, relative to `codex-rs`. Every struct and enum in the schema must appear
 * here.
 */
export const SOURCES = [
  "config/src/browser_computer_use_requirements.rs",
  "config/src/browser_use.rs",
  "config/src/computer_use.rs",
  "config/src/config_toml.rs",
  "config/src/hook_config.rs",
  "config/src/mcp_ema.rs",
  "config/src/mcp_types.rs",
  "config/src/permissions_toml.rs",
  "config/src/profile_toml.rs",
  "config/src/shell_environment_policy.rs",
  "config/src/skills_config.rs",
  "config/src/tui_effects.rs",
  "config/src/tui_keymap.rs",
  "config/src/tui_rendering.rs",
  "config/src/types.rs",
  "features/src/feature_configs.rs",
  "features/src/lib.rs",
  "features/src/runtime_auth.rs",
  "model-provider-info/src/capabilities.rs",
  "model-provider-info/src/gateway_oauth.rs",
  "model-provider-info/src/lib.rs",
  "model-provider-info/src/oauth_session.rs",
  "network-policy-types/src/lib.rs",
  "network-proxy/src/aws_sigv4.rs",
  "network-proxy/src/config.rs",
  "network-proxy/src/mitm_hook.rs",
  "network-proxy/src/secret_substitution.rs",
  "protocol/src/config_types.rs",
  "protocol/src/guardian_transcript.rs",
  "protocol/src/hooks.rs",
  "protocol/src/memory_version.rs",
  "protocol/src/openai_models.rs",
  "protocol/src/openai_models/guardian_v2.rs",
  "protocol/src/permissions.rs",
  "protocol/src/protocol.rs",
];

/** Length limits for Guardian settings. */
const GUARDIAN_TOKENS = "Shape::Integer(100, 100_000)";

/** Wait times can't be negative. */
const WAIT = "Shape::Integer(0, i64::MAX)";

/**
 * The maximum number of seconds `Duration` accepts is the largest `f64` below 2 to the power of 64. See
 * https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/mcp_types.rs#L749-L756 for the conversion.
 */
const SECONDS = "Shape::Between(0.0, f64::from_bits((u64::MAX as f64).to_bits() - 1))";

/**
 * Fields and types with custom parsers or range checks after parsing have been checked against the corresponding
 * functions. An empty value keeps the schema's type. Other values describe the forms the program actually accepts.
 */
const CUSTOM = {
  "ConfigToml.model_providers": null,
  "FeaturesToml.guardianv2": null,
  "FeaturesToml.guardianv3": null,
  ForcedChatgptWorkspaceIds: null,
  "GuardianV2ConfigToml.async_classifier_conversation_token_limit": "Shape::Integer(1, i64::MAX)",
  "GuardianV2ConfigToml.max_action_tokens": GUARDIAN_TOKENS,
  "GuardianV2ConfigToml.max_classifier_instruction_tokens": GUARDIAN_TOKENS,
  "GuardianV2ConfigToml.max_parent_compaction_tokens": GUARDIAN_TOKENS,
  "GuardianV2ConfigToml.review_threshold": "Shape::Between(0.0, 1.0)",
  "GuardianV2TranscriptConfigToml.max_message_entry_tokens": GUARDIAN_TOKENS,
  "GuardianV2TranscriptConfigToml.max_message_transcript_tokens": GUARDIAN_TOKENS,
  "GuardianV2TranscriptConfigToml.max_recent_non_user_entries": "Shape::Integer(1, i64::MAX)",
  "GuardianV2TranscriptConfigToml.max_tool_entry_tokens": GUARDIAN_TOKENS,
  "GuardianV2TranscriptConfigToml.max_tool_transcript_tokens": GUARDIAN_TOKENS,
  "HookHandlerConfig.input": null,
  "MultiAgentV2ConfigToml.default_wait_timeout_ms": WAIT,
  "MultiAgentV2ConfigToml.max_wait_timeout_ms": WAIT,
  "MultiAgentV2ConfigToml.min_wait_timeout_ms": WAIT,
  KeybindingsSpec: null,
  NetworkMitmToml: null,
  "NetworkMitmToml.version": "Shape::Integer(2, 2)",
  "PluginMcpServerConfig.ema_auth": "Shape::Any",
  "RawMcpServerConfig.startup_timeout_sec": SECONDS,
  "RawMcpServerConfig.tool_timeout_sec": SECONDS,
  ReasoningEffort: "Shape::Filled",
  ShellEnvironmentPolicyToml: null,
  // The legacy form is a switch that the program reads and ignores.
  "ToolsToml.web_search": "Shape::OneOf(&[Shape::Switch, WEB_SEARCH_TOOL_CONFIG])",
  "Tui.max_conversation_width": "Shape::Integer(20, u16::MAX as i64)",
  "Tui.mouse_scroll_speed": "Shape::Positive",
  // Invalid settings fall back to the built-in status line.
  "Tui.status_line_provider": "Shape::Any",
  WireApi: null,
};

/** Ranges for integer types. TOML integers must fit in a signed 64-bit value. */
const INTEGERS = {
  int32: ["i32::MIN as i64", "i32::MAX as i64"],
  int64: ["i64::MIN", "i64::MAX"],
  uint8: ["0", "u8::MAX as i64"],
  uint16: ["0", "u16::MAX as i64"],
  uint32: ["0", "u32::MAX as i64"],
  uint64: ["0", "i64::MAX"],
  uint: ["0", "i64::MAX"],
};

/**
 * Parsing rules for one type in the source. The `words` list holds legacy enum spellings, `fields` holds old field
 * names, and `custom` identifies fields with custom parsers.
 */
function emptyRules() {
  return {
    refuses: false,
    hidden: [],
    variants: [],
    words: [],
    fields: [],
    nonZero: new Set(),
    rest: null,
    custom: [],
  };
}

/** Extracts parsing rules for each type. Reads the source only as text. */
export function serdeRules(source) {
  const types = new Map();
  const manual = new Set();
  let current = null;
  let variants = false;
  let attributes = "";
  let variant;
  // Collapse multiline attributes onto one line first.
  const text = source.replace(/#\[(?:serde|schemars)\([\s\S]*?\)\]/g, (all) => all.replace(/\s+/g, " "));
  for (const line of text.split("\n")) {
    if (/^\s*#\[/.test(line)) {
      attributes += line;
      continue;
    }
    if (/^\s*(\/\/.*)?$/.test(line)) continue;
    const declared = line.match(/^(?:pub(?:\([^)]*\))? )?(struct|enum) (\w+)/);
    const parsed = line.match(/^impl<'de> Deserialize<'de> for (\w+)/);
    if (parsed) manual.add(parsed[1]);
    if (declared) {
      current = emptyRules();
      variant = null;
      current.casing = attributes.match(/rename_all = "([^"]+)"/)?.[1];
      variants = declared[1] === "enum";
      current.refuses = /serde\([^)]*deny_unknown_fields/.test(attributes);
      const renamed = attributes.match(/schemars\([^)]*rename = "(\w+)"/);
      types.set(renamed?.[1] ?? declared[2], current);
    } else if (line.startsWith("}")) {
      current = null;
    } else if (current) {
      const member = line.match(/^( *)(?:pub(?:\([^)]*\))? )?(\w+)\s*(?::\s*(.*))?/);
      const name = attributes.match(/serde\([^)]*rename = "([^"]+)"/)?.[1] ?? member?.[2];
      // Enum variants are indented four spaces. Deeper indentation marks the variant's own fields.
      const isWord = variants && member?.[1].length === 4;
      for (const [, alias] of attributes.matchAll(/alias = "([^"]+)"/g))
        if (isWord) current.words.push(alias);
        else current.fields.push({ name, alias });
      if (/serde\([^)]*with = /.test(attributes)) current.custom.push(name);
      const hidden = /schemars\(skip\)/.test(attributes);
      const skipped = /serde\([^)]*\bskip(?:_deserializing)?\b/.test(attributes);
      if (isWord) {
        variant = null;
        if (hidden && !skipped) {
          const word = current.casing === "snake_case" ? constant(name).toLowerCase() : name;
          variant = { word, members: [] };
          current.variants.push(variant);
        }
      } else if (member?.[3] && !skipped) {
        const raw = member[3].replace(/,$/, "");
        const optional = raw.match(/^Option<(.+)>$/);
        const field = { name, raw: optional?.[1] ?? raw, required: !optional && !/\bdefault\b/.test(attributes) };
        if (variant) variant.members.push(field);
        else if (!variants && hidden) current.hidden.push(field);
      }
      if (/\bNonZero\w+/.test(member?.[3] ?? "")) current.nonZero.add(name);
      if (/\bflatten\b/.test(attributes)) current.rest = member?.[3]?.match(/Map<String, (\w+)>/)?.[1] ?? null;
    }
    attributes = "";
  }
  for (const name of manual) if (types.has(name)) types.get(name).custom.push("");
  return types;
}

/** Converts a type name to a constant name, such as `AgentRoleToml` to `AGENT_ROLE_TOML`. */
function constant(name) {
  return name
    .replace(/([a-z\d])([A-Z])/g, "$1_$2")
    .replace(/([A-Z])([A-Z][a-z])/g, "$1_$2")
    .toUpperCase();
}

/** Converts a schema into `Shape` expressions. */
class Writer {
  constructor(schema, rules) {
    this.definitions = schema.definitions;
    this.rules = rules;
  }

  /** Restores fields that the schema hides but the program still reads, using their actual Rust types. */
  hiddenShape({ name, raw }, type) {
    const custom = CUSTOM[`${type}.${name}`];
    if (custom) return custom;
    if (raw === "String" || raw === "AbsolutePathBuf") return "Shape::Text";
    if (raw === "bool") return "Shape::Switch";
    const int = raw.match(/^(u|i)(\d+)$/);
    if (int) return this.integer({ format: (int[1] === "u" ? "uint" : "int") + int[2] }, type, name);
    const list = raw.match(/^Vec<(.+)>$/);
    if (list) return `Shape::List(&${this.hiddenShape({ name, raw: list[1] }, type)}, 0)`;
    return this.reference(raw);
  }

  /**
   * Fully hidden tables have no schema. Generates them from the field definitions in the source, including which fields
   * are required.
   */
  sourceTable(members, type, refuses) {
    const fields = members.map((field) => this.sourceField(field, type));
    return `Shape::Object(&[${fields.join(", ")}], Others::${refuses ? "Refused" : "Ignored"})`;
  }

  /** Fields with defaults and fields of type `Option` can be omitted. */
  sourceField(field, type) {
    return `${field.required ? "required" : "field"}(${JSON.stringify(field.name)}, ${this.hiddenShape(field, type)})`;
  }

  /** The shape of a value. The enclosing type is `type` and the field name is `key`. */
  shape(schema, type, key) {
    const custom = CUSTOM[key ? `${type}.${key}` : type];
    if (custom) return custom;
    if (schema === true) return "Shape::Any";
    if (schema.$ref) return this.reference(schema.$ref.split("/").at(-1));
    if (schema.properties || schema.additionalProperties !== undefined) return this.object(schema, key ? null : type);
    const single = schema.allOf?.filter((part) => !part.not);
    if (single?.length === 1) return this.shape(single[0], type, key);
    if (schema.oneOf || schema.anyOf) return this.choices(schema.oneOf ?? schema.anyOf, type, key);
    if (schema.enum) return this.words(schema.enum, type);
    switch (schema.type) {
      case "boolean":
        return "Shape::Switch";
      case "string":
        return "Shape::Text";
      case "number":
        return "NUMBER";
      case "integer":
        return this.integer(schema, type, key);
      case "array":
        return `Shape::List(&${this.shape(schema.items ?? true, type, key)}, 0)`;
      case "object":
        return this.object(schema, type);
      default:
        if (Object.keys(schema).every((name) => name === "description" || name === "default")) return "Shape::Any";
        throw new Error(`Codex schema: can't express ${type}.${key}: ${JSON.stringify(schema)}`);
    }
  }

  /** References another type. Expands aliases for primitive types inline. */
  reference(name) {
    const target = this.definitions[name];
    if (!target) throw new Error(`Codex schema: no definition for ${name}`);
    return this.isNamed(name) ? constant(name) : this.shape(target, name);
  }

  /** Whether the generator emits a constant for this type. */
  isNamed(name) {
    const { enum: words, oneOf, anyOf, properties, additionalProperties, type } = this.definitions[name];
    return Boolean(words || oneOf || anyOf || properties || additionalProperties !== undefined || type === "object");
  }

  /** Limits integers to the range of their type. */
  integer({ format }, type, key) {
    const range = INTEGERS[format];
    if (!range) throw new Error(`Codex schema: unknown integer ${format} at ${type}.${key}`);
    const least = this.rules.get(type)?.nonZero.has(key) ? "1" : range[0];
    return `Shape::Integer(${least}, ${range[1]})`;
  }

  /** The allowed strings, including legacy spellings from the source. */
  words(words, type) {
    const all = [...words, ...(this.rules.get(type)?.words ?? [])];
    return `Shape::Word(&[${[...new Set(all)].map((word) => JSON.stringify(word)).join(", ")}])`;
  }

  /** One of several possible forms. Combines alternatives that each specify a single string. */
  choices(choices, type, key) {
    const tag = tagOf(choices);
    if (tag) return this.tagged(choices, tag, type);
    const words = choices.flatMap((choice) => choice.enum ?? []);
    const others = choices
      .filter((choice) => !choice.enum)
      .map((choice) => (isVariant(choice) ? this.object(choice, type, true) : this.shape(choice, type, key)));
    const all = words.length ? [this.words(words, type), ...others] : others;
    return all.length === 1 ? all[0] : `Shape::OneOf(&[${all.join(", ")}])`;
  }

  /** A table whose `tag` field determines the remaining fields by its string value. */
  tagged(choices, tag, type) {
    const variants = choices.map((choice) => {
      const { [tag]: word, ...properties } = choice.properties;
      const required = choice.required.filter((name) => name !== tag);
      return `(${JSON.stringify(word.enum[0])}, ${this.object({ ...choice, properties, required }, type)})`;
    });
    for (const { word, members } of this.rules.get(type)?.variants ?? [])
      variants.push(`(${JSON.stringify(word)}, ${this.sourceTable(members, type, this.rules.get(type).refuses)})`);
    return `Shape::Tagged(${JSON.stringify(tag)}, &[${variants.join(", ")}])`;
  }

  /**
   * A table with fixed fields or arbitrary keys. With `alone`, reject extra keys unless the schema or a flattened field
   * defines their type.
   */
  object(schema, type, alone = false) {
    const { refuses, hidden, fields: renamed, rest } = this.rules.get(type) ?? emptyRules();
    const required = new Set(schema.required ?? []);
    const fields = Object.entries(schema.properties ?? {}).flatMap(([name, value]) => {
      const shape = this.shape(value, type, name);
      const old = renamed.filter((field) => field.name === name);
      const own = `${required.has(name) && !old.length ? "required" : "field"}(${JSON.stringify(name)}, ${shape})`;
      return [own, ...old.map(({ alias }) => `field(${JSON.stringify(alias)}, ${shape})`)];
    });
    for (const field of hidden)
      if (!Object.hasOwn(schema.properties ?? {}, field.name)) fields.push(this.sourceField(field, type));
    let others = "Others::Ignored";
    if (typeof schema.additionalProperties === "object")
      others = `Others::Shaped(&${this.shape(schema.additionalProperties, type)})`;
    else if (rest) others = `Others::Shaped(&${rest === "bool" ? "Shape::Switch" : this.reference(rest)})`;
    else if (alone || refuses) others = "Others::Refused";
    const item = others.match(/^Others::Shaped\(&(.*)\)$/s);
    if (!fields.length && item) return `Shape::Map(&${item[1]})`;
    if (!fields.length && others === "Others::Ignored") return "Shape::Map(&Shape::Any)";
    return `Shape::Object(&[${fields.join(", ")}], ${others})`;
  }
}

/**
 * Returns the name of a required field shared by all table variants when a single string value in that field
 * distinguishes each variant.
 */
function tagOf(choices) {
  const single = (choice, name) => choice.required?.includes(name) && choice.properties[name].enum?.length === 1;
  const names = Object.keys(choices[0].properties ?? {});
  return names.find((name) => choices.every((choice) => choice.properties?.[name] && single(choice, name)));
}

/**
 * An enum variant whose key names the chosen variant and whose value holds its contents. The program accepts exactly
 * one such key.
 */
function isVariant({ properties, required, additionalProperties }) {
  return additionalProperties === false && required?.length === 1 && Object.keys(properties).length === 1;
}

/**
 * Lists only features with their own settings. Most feature flags are booleans, and the program also reads unknown
 * feature names as switches.
 */
function onlyStructured(features) {
  const isSwitch = (schema) => schema.type === "boolean";
  const properties = Object.entries(features.properties).filter(([, schema]) => !isSwitch(schema));
  return { type: "object", properties: Object.fromEntries(properties), additionalProperties: { type: "boolean" } };
}

/** Emits one declaration for each constant reachable from `root`. */
function referenced(root, shapes) {
  const used = new Set();
  const visit = (text) => {
    for (const [name] of text.matchAll(/\b[A-Z][A-Z\d_]+\b/g))
      if (shapes.has(name) && !used.has(name)) {
        used.add(name);
        visit(shapes.get(name));
      }
  };
  visit(root);
  return [...shapes].filter(([name]) => used.has(name)).map(([name, shape]) => `const ${name}: Shape = ${shape};`);
}

/** Generates the entire Rust source file. The `version` parameter identifies the Codex version the inputs describe. */
export function codexShapes(schema, sources, version) {
  const rules = new Map(sources.flatMap((source) => [...serdeRules(source)]));
  // Deserialization reads the inner type first. That type checks for unknown keys. See
  // https://github.com/openai/codex/blob/rust-v0.180.0/codex-rs/config/src/permissions_toml.rs#L476 for the definition.
  if (rules.has("NetworkMitmToml") && rules.has("NetworkMitmTomlUnchecked"))
    rules.get("NetworkMitmToml").refuses = rules.get("NetworkMitmTomlUnchecked").refuses;
  const definitions = structuredClone(schema.definitions);
  definitions.FeaturesToml = onlyStructured(schema.properties.features);
  const features = { $ref: "#/definitions/FeaturesToml" };
  const properties = { ...schema.properties, features };
  if (definitions.ConfigProfile?.properties.features) definitions.ConfigProfile.properties.features = features;
  const writer = new Writer({ definitions }, rules);
  const names = Object.keys(definitions)
    .filter((name) => writer.isNamed(name))
    .sort();
  const missing = names.filter((name) => !name.startsWith("FeatureToml_for_") && !rules.has(name));
  if (missing.length) throw new Error(`Codex: no source for ${missing.join(", ")}. Add its file to SOURCES`);
  const unread = [...names, "ConfigToml"]
    .flatMap((name) => (rules.get(name)?.custom ?? []).map((field) => (field ? `${name}.${field}` : name)))
    .filter((name) => !(name in CUSTOM));
  if (unread.length) throw new Error(`Codex: read how ${unread.join(", ")} parse, then add them to CUSTOM`);
  const root = writer.object({ properties }, "ConfigToml");
  const items = referenced(root, new Map(names.map((name) => [constant(name), writer.shape(definitions[name], name)])));
  const url = `https://github.com/openai/codex/blob/rust-v${version}/codex-rs/core/config.schema.json`;
  return [
    "//! Types and allowed values for each key in `config.toml`. Generated by",
    "//! `scripts/catalog/codex-shapes.mjs`. A version upgrade requires running `pnpm catalog:update`.",
    `//! See <${url}>.`,
    "use crate::format::shape::{Others, Shape, field, required};",
    "",
    `pub(super) const VERIFIED: [u32; 3] = [${version.split(".").join(", ")}];`,
    "",
    `pub(super) const ROOT: Shape = ${root};`,
    "",
    "const NUMBER: Shape = Shape::Between(f64::MIN, f64::MAX);",
    "",
    items.join("\n\n"),
    "",
  ].join("\n");
}

/** Formats the result with the repository's toolchain to match `cargo fmt`. */
function formatted(rust) {
  const cwd = fileURLToPath(new URL("../../", import.meta.url));
  const options = { cwd, input: rust, encoding: "utf8" };
  const { status, stdout, stderr, error } = spawnSync("rustfmt", ["--edition", "2024"], options);
  if (status !== 0) throw new Error(`rustfmt: ${error?.message ?? stderr}`);
  return stdout;
}

/**
 * Generates shapes from the sources for the verified version. If a directory is supplied, reads `codex/<path>` from it.
 */
export async function currentShapes(from) {
  const version = verifiedVersion("codex");
  const root = `https://raw.githubusercontent.com/openai/codex/rust-v${version}/codex-rs`;
  const page = (path) => toolPage(from, "codex", path, `${root}/${path}`);
  const [schema, ...sources] = await Promise.all(["core/config.schema.json", ...SOURCES].map(page));
  return formatted(codexShapes(JSON.parse(schema), sources, version));
}
