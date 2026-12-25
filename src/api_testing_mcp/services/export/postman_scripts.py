"""JavaScript that repeats a step's assertions and extractions in Postman."""

from __future__ import annotations

import json
import re

from ...models import Assertion
from ..execution.extraction import path_segments
from ..runs.assertions import FIELD_ROOT

# Mirrors the behaviour of services/runs/assertions.py.
HELPERS = """\
let body;
try { body = pm.response.json(); } catch (e) { body = pm.response.text(); }
const get = (node, path) => path.reduce((value, key) =>
    value !== null && typeof value === 'object' &&
    Object.prototype.hasOwnProperty.call(value, key) ? value[key] : undefined, node);
const header = (name) => pm.response.headers.has(name) ? pm.response.headers.get(name) : undefined;
const typeOf = (value) => value === null ? 'null' : Array.isArray(value) ? 'array' : typeof value;"""


def _js(value) -> str:
    return json.dumps(value)


def _value(source: str, path: str) -> str:
    """The JavaScript expression for a field."""
    if source == "status":
        return "pm.response.code"
    if source == "duration_ms":
        return "pm.response.responseTime"
    segments = path_segments(path)
    if source == "headers":
        return f"header({_js('.'.join(map(str, segments)))})"
    if source == "cookies":
        return f"pm.cookies.get({_js('.'.join(map(str, segments)))})"
    return f"get(body, {_js(segments)})"


def _check(operator: str, expected) -> str:
    want = _js(expected)
    if operator == "equals":
        return f"pm.expect(actual).to.eql({want});"
    if operator == "not_equals":
        return f"if (actual !== undefined) pm.expect(actual).to.not.eql({want});"
    if operator == "in":
        return f"pm.expect({want}).to.deep.include(actual);"
    if operator == "not_in":
        return f"if (actual !== undefined) pm.expect({want}).to.not.deep.include(actual);"
    if operator == "exists":
        negation = "" if expected is False else "not."
        return f"pm.expect(actual).to.{negation}be.undefined;"
    if operator == "type":
        if expected == "integer":
            return "pm.expect(Number.isInteger(actual)).to.be.true;"
        return f"pm.expect(typeOf(actual)).to.eql({want});"
    if operator == "contains":
        return (
            "if (typeOf(actual) === 'object') "
            f"pm.expect(actual).to.have.property({want});\n"
            f"    else pm.expect(actual).to.include({want});"
        )
    return f"pm.expect(actual).to.be.below({want});"  # less_than


def test_script(assertions: list[Assertion], extract: dict[str, str]) -> list[str]:
    lines = [HELPERS]
    if not assertions:
        lines.append(
            "pm.test('status is below 400', () => "
            "pm.expect(pm.response.code).to.be.below(400));"
        )
    for assertion in assertions:
        root = FIELD_ROOT.match(assertion.field)
        title = f"{assertion.field} {assertion.operator} {_js(assertion.expected_value)}"
        if root is None:
            lines.append(f"pm.test({_js(title)}, () => pm.expect.fail('unknown field'));")
            continue
        value = _value(root[1], assertion.field[root.end() :])
        lines.append(
            f"pm.test({_js(title[:200])}, () => {{\n"
            f"    const actual = {value};\n"
            f"    {_check(assertion.operator, assertion.expected_value)}\n"
            "});"
        )
    for name, expression in extract.items():
        text = expression.strip()
        root = re.match(r"(status|headers|cookies|body|\$)(?=$|\.|\[)", text)
        if not root:
            continue
        source = "body" if root[1] == "$" else root[1]
        lines.append(
            "{\n"
            f"    const value = {_value(source, text[root.end():])};\n"
            "    if (value !== undefined && value !== null) pm.collectionVariables.set("
            f"{_js(name)}, typeof value === 'string' ? value : JSON.stringify(value));\n"
            "}"
        )
    return "\n".join(lines).split("\n")
