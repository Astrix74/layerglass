// Uses a temporary Git repository to check which targets local links can reach.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { checkDocuments } from "../check-docs.mjs";

function fixture(t) {
  const cwd = mkdtempSync(join(tmpdir(), "layerglass-docs-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const write = (path, value) => {
    mkdirSync(dirname(join(cwd, path)), { recursive: true });
    writeFileSync(join(cwd, path), value);
  };
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith("GIT_")));
  execFileSync("git", ["init", "-q"], { cwd, env });
  write("README.md", "[Guide](docs/file%20name.md#说明)");
  write("docs/file name.md", "# 说明");
  execFileSync("git", ["add", "."], { cwd, env });
  return { cwd, write };
}

test("skips external links and fails when a moved document leaves a broken link", (t) => {
  const { cwd, write } = fixture(t);
  write("docs/links.md", "[External](https://example.invalid)");
  checkDocuments(cwd);
  rmSync(join(cwd, "docs/file name.md"));
  assert.throws(() => checkDocuments(cwd), /README\.md/);
});

test("rejects links to ignored build artifacts even when they exist", (t) => {
  const { cwd, write } = fixture(t);
  write(".gitignore", "/build/\n");
  write("build/report.json", "{}");
  write("docs/links.md", "[Directory](../docs)");
  checkDocuments(cwd);
  write("docs/links.md", "[Build output](../build/report.json)");
  assert.throws(() => checkDocuments(cwd), /build\/report\.json/);
});

test("rejects links outside the repository and skips examples in Rust fixtures", (t) => {
  const { cwd, write } = fixture(t);
  write("crates/example/tests/README.md", "[Example](missing.md)");
  checkDocuments(cwd);
  write("docs/links.md", "[Outside](../..)");
  assert.throws(() => checkDocuments(cwd), /links\.md/);
});

test("decodes paths and Chinese anchors and reports the original link after a heading changes", (t) => {
  const { cwd, write } = fixture(t);
  write("README.md", "[Details](docs/file%20name.md#%E8%AF%B4%E6%98%8E)");
  checkDocuments(cwd);
  write("docs/file name.md", "## Another heading");
  assert.throws(() => checkDocuments(cwd), /README\.md.*file%20name\.md#%E8/);
});

test("accounts for case, punctuation and duplicate headings on the same page", (t) => {
  const { cwd, write } = fixture(t);
  const headings = "## Choose `OpenCode`!\n## Choose Opencode\n### Choose opencode-1";
  write("docs/index.md", `${headings}\n[Second](#choose-opencode-1) [Third](#choose-opencode-1-1)`);
  checkDocuments(cwd);
  write("docs/index.md", `${headings}\n[Missing](#choose-opencode-2)`);
  assert.throws(() => checkDocuments(cwd), /index\.md.*#choose-opencode-2/);
});

test("strips emphasis from headings and keeps underscores inside words and inline code", (t) => {
  const { cwd, write } = fixture(t);
  const headings = "## _Update_ now\n## __Update__ now\n## foo_bar and `_code_`";
  write("docs/index.md", `${headings}\n[One](#update-now) [Two](#update-now-1) [Three](#foo_bar-and-_code_)`);
  checkDocuments(cwd);
  write("docs/index.md", `${headings}\n[Broken](#_update_-now)`);
  assert.throws(() => checkDocuments(cwd), /index\.md.*#_update_-now/);
});

test("checks heading anchors in links with titles", (t) => {
  const { cwd, write } = fixture(t);
  write("docs/index.md", '[Guide](file%20name.md#说明 "Open the guide")');
  checkDocuments(cwd);
  write("docs/index.md", '[Guide](file%20name.md#old-heading "Open the guide")');
  assert.throws(() => checkDocuments(cwd), /index\.md.*#old-heading/);
});

test("checks heading anchors in reference definitions", (t) => {
  const { cwd, write } = fixture(t);
  write("docs/index.md", "[Guide][ref]\n\n[ref]: file%20name.md#说明");
  checkDocuments(cwd);
  write("docs/index.md", "[Guide][ref]\n\n[ref]: file%20name.md#old-heading");
  assert.throws(() => checkDocuments(cwd), /index\.md.*#old-heading/);
});

test("treats one level of parentheses in a link as part of the file name", (t) => {
  const { cwd, write } = fixture(t);
  write("docs/a(b).md", "# Heading");
  write("docs/index.md", "[Guide](a(b).md#heading)");
  checkDocuments(cwd);
  write("docs/index.md", "[Guide](a(b).md#old-heading)");
  assert.throws(() => checkDocuments(cwd), /index\.md.*a\(b\)\.md#old-heading/);
});

test("reports missing images across documents together", (t) => {
  const { cwd, write } = fixture(t);
  write("README.md", "![Example](en.gif)");
  write("README.zh-CN.md", "![Example](zh.gif)");
  assert.throws(
    () => checkDocuments(cwd),
    (error) => {
      assert.match(error.message, /README\.md.*en\.gif/);
      assert.match(error.message, /README\.zh-CN\.md.*zh\.gif/);
      return true;
    },
  );
});

test("checks HTML links and images for both light and dark modes", (t) => {
  const { cwd, write } = fixture(t);
  const picture =
    '<a href="LICENSE"><img src="https://example.com/badge.svg"></a>\n<picture>\n' +
    '  <source media="(prefers-color-scheme: dark)" srcset="dark.webp">\n  <img alt="Window" src="light.webp">\n</picture>';
  write("README.md", picture);
  assert.throws(
    () => checkDocuments(cwd),
    (error) => {
      for (const name of ["LICENSE", "dark.webp", "light.webp"]) assert.match(error.message, new RegExp(name));
      assert.doesNotMatch(error.message, /badge/);
      return true;
    },
  );
  for (const name of ["LICENSE", "dark.webp", "light.webp"]) write(name, "Content");
  checkDocuments(cwd);
});

test("ignores links and headings in fenced code blocks", (t) => {
  const { cwd, write } = fixture(t);
  const example = "````md\n```\n## Example\n[Link](missing.md)\n````\n~~~\n[Example](#empty)\n~~~";
  write("docs/index.md", example);
  checkDocuments(cwd);
  write("docs/index.md", `${example}\n[Broken](#example)`);
  assert.throws(() => checkDocuments(cwd), /index\.md.*#example/);
});

for (const path of [".github/PULL_REQUEST_TEMPLATE.md", ".github/ISSUE_TEMPLATE/bug.yml"]) {
  test(`resolves links in ${path} relative to the template directory`, (t) => {
    const { cwd, write } = fixture(t);
    const prefix = path.endsWith(".md") ? "" : "body:\n  - type: markdown\n    attributes:\n      value: |\n        ";
    const link = (anchor) => {
      const directory = path.endsWith(".md") ? "../" : "../../";
      const markdown = `[Guide](${directory}docs/file%20name.md#${anchor})`;
      write(path, prefix + markdown);
    };
    link("说明");
    checkDocuments(cwd);
    link("old-heading");
    assert.throws(() => checkDocuments(cwd), /\.github\/.*#old-heading/);
  });
}
