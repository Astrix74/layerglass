// Checks the rules for generating the Codex type table with small source and schema snippets.
import assert from "node:assert/strict";
import { test } from "node:test";

import { codexShapes, serdeRules } from "../catalog/codex-shapes.mjs";

/** Generates a type table from the `config.toml` keys in `properties`. */
const shapes = (properties, definitions, source) =>
  codexShapes(
    { properties: { features: { type: "object", properties: {} }, ...properties }, definitions },
    ["pub struct ConfigToml {\n}\npub struct FeaturesToml {\n}\n", source],
    "1.2.3",
  );

test("old names of words and fields are both accepted", () => {
  const rules = serdeRules(`
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[serde(alias = "legacy")]
    Current,
    Detailed {
        #[serde(alias = "old_size")]
        size: u32,
    },
}

pub struct Agents {
    #[serde(
        default,
        rename = "limit",
        alias = "max"
    )]
    pub count: Option<NonZeroUsize>,
}
`);
  assert.deepEqual(rules.get("Mode").words, ["legacy"]);
  assert.deepEqual(rules.get("Mode").fields, [{ name: "size", alias: "old_size" }]);
  assert.deepEqual(rules.get("Agents").fields, [{ name: "limit", alias: "max" }]);
  assert.ok(rules.get("Agents").nonZero.has("limit"));
});

test("only a table that refuses unknown keys in the source refuses them here", () => {
  const table = { type: "object", additionalProperties: false, properties: { on: { type: "boolean" } } };
  const rust = shapes(
    { strict: { $ref: "#/definitions/Strict" }, loose: { $ref: "#/definitions/Loose" } },
    { Strict: table, Loose: table },
    `#[serde(deny_unknown_fields)]
pub struct Strict {
    on: bool,
}
pub struct Loose {
    on: bool,
}
`,
  );
  assert.match(rust, /const STRICT: Shape = Shape::Object\(&\[field\("on", Shape::Switch\)\], Others::Refused\)/);
  assert.match(rust, /const LOOSE: Shape = Shape::Object\(&\[field\("on", Shape::Switch\)\], Others::Ignored\)/);
});

test("a table with a naming field lists its variants, and an enum of tables takes one key", () => {
  const word = (text) => ({ type: "string", enum: [text] });
  const variant = (type, properties, required) => ({
    type: "object",
    properties: { type: word(type), ...properties },
    required: ["type", ...required],
  });
  const only = (name) => ({
    type: "object",
    additionalProperties: false,
    properties: { [name]: { type: "string" } },
    required: [name],
  });
  const rust = shapes(
    { hook: { $ref: "#/definitions/Hook" }, secret: { $ref: "#/definitions/Secret" } },
    {
      Hook: { oneOf: [variant("run", { command: { type: "string" } }, ["command"]), variant("ask", {}, [])] },
      Secret: { oneOf: [only("env"), only("file")] },
      Unused: { type: "string", enum: ["x"] },
    },
    "pub enum Hook {\n}\npub enum Secret {\n}\npub enum Unused {\n}\n",
  );
  assert.match(
    rust,
    /HOOK: Shape = Shape::Tagged\("type", &\[\("run", Shape::Object\(&\[required\("command", Shape::Text\)\], Others::Ignored\)\), \("ask", /,
  );
  assert.match(rust, /Shape::Object\(&\[required\("env", Shape::Text\)\], Others::Refused\)/);
  assert.doesNotMatch(rust, /UNUSED/);
});

test("integers keep the range of their Rust type", () => {
  const limits = {
    type: "object",
    required: ["port"],
    properties: { port: { type: "integer", format: "uint16" }, wait: { type: "integer", format: "uint64" } },
  };
  const rust = shapes(
    { limits: { $ref: "#/definitions/Limits" } },
    { Limits: limits },
    "pub struct Limits {\n    port: u16,\n    wait: Option<NonZeroU64>,\n}\n",
  );
  assert.match(rust, /required\("port", Shape::Integer\(0, u16::MAX as i64\)\)/);
  assert.match(rust, /field\("wait", Shape::Integer\(1, i64::MAX\)\)/);
});

test("a type without source or with its own parser stops the update", () => {
  const properties = { level: { $ref: "#/definitions/Level" } };
  const definitions = { Level: { type: "string", enum: ["low"] } };
  assert.throws(() => shapes(properties, definitions, ""), /no source for Level/);
  const parser = "pub enum Level {\n    Low,\n}\nimpl<'de> Deserialize<'de> for Level {\n}\n";
  assert.throws(() => shapes(properties, definitions, parser), /read how Level parse/);
});

test("schema omissions still follow the deserialized field and tagged variant types", () => {
  const rust = shapes(
    { data: { $ref: "#/definitions/Data" }, store: { $ref: "#/definitions/Store" } },
    {
      Data: { type: "object", properties: {} },
      Store: { oneOf: [{ type: "object", required: ["type"], properties: { type: { enum: ["disk"] } } }] },
    },
    `pub struct Data {
    #[schemars(skip)]
    pub seconds: Option<u64>,
    #[serde(skip)]
    #[schemars(skip)]
    pub internal: bool,
}
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Store {
    Disk {},
    #[schemars(skip)]
    InRam {
        key: String,
    },
}`,
  );
  assert.match(rust, /field\("seconds", Shape::Integer\(0, i64::MAX\)\)/);
  assert.doesNotMatch(rust, /internal/);
  assert.match(rust, /"in_ram", Shape::Object\(&\[required\("key", Shape::Text\)/);
});

test("MITM settings inherit the field policy of their deserialization type", () => {
  const rust = shapes(
    { proxy: { $ref: "#/definitions/NetworkMitmToml" } },
    { NetworkMitmToml: { type: "object", properties: { version: { type: "integer" } } } },
    `
pub struct NetworkMitmToml {
    pub version: Option<u8>,
}
#[serde(deny_unknown_fields)]
struct NetworkMitmTomlUnchecked {
    version: Option<u8>,
}
`,
  );
  assert.match(rust, /const NETWORK_MITM_TOML:[^;]+Others::Refused/);
});
