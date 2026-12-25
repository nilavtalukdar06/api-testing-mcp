"""Turn a description such as "log in, then create an order" into one test case.

Matching is by keywords: a step is either written as "METHOD /path" or is
matched on its verb and nouns. IDs and tokens are carried between steps.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Any

from fastmcp.exceptions import ToolError

from ...schemas import StepSpec, TestCaseSpec
from .builder import (
    PATH_PARAMETER,
    Baseline,
    body_assertions,
    build_baseline,
    placeholder,
    success_status,
    variable_name,
)
from .context import EndpointContext
from .sampling import flatten, schema_type

VERBS = {
    "POST": "create add register submit post send place upload signup login signin authenticate",
    "GET": "get fetch read view retrieve list show check verify search find see",
    "PUT PATCH": "update edit change modify rename set",
    "DELETE": "delete remove destroy cancel",
}
VERB_METHODS = {
    verb: methods.split() for methods, verbs in VERBS.items() for verb in verbs.split()
}
LOGIN_WORDS = {"login", "signin", "authenticate"}
STOP_WORDS = set("a an the to of for with and new my their his her its that this it in on by user's all".split())
EXPLICIT = re.compile(r"\b(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+(/[^\s,;]*)", re.IGNORECASE)
TOKEN_FIELDS = ("access_token", "accessToken", "token", "jwt", "id_token")
CREDENTIAL_FIELDS = {"email", "username", "password"}


@dataclass
class Match:
    context: EndpointContext
    text: str
    is_login: bool


def split_steps(description: str) -> list[str]:
    verbs = "|".join(sorted([*VERB_METHODS, "log", "sign"], key=len, reverse=True))
    soft = rf"(?:,|\band\b)\s*(?=(?:{verbs}|GET|POST|PUT|PATCH|DELETE)\b)"
    hard = r"\n|;|->|→|\bthen\b|\bafter that\b|\bfinally\b|(?<=[a-z])\.\s"
    parts = re.split(f"{hard}|{soft}", description, flags=re.IGNORECASE)
    cleaned = (
        re.sub(r"^\s*(?:\d+[.)]|[-*])\s*|\s+and\s*$", "", p).strip(" .,") for p in parts
    )
    return [p for p in cleaned if p and p.lower() not in ("and", "first", "next")]


def _singular(word: str) -> str:
    if word.endswith("ies") and len(word) > 4:
        return word[:-3] + "y"
    if word.endswith(("sses", "xes")):
        return word[:-2]
    return word[:-1] if word.endswith("s") and not word.endswith("ss") else word


def _words(text: str) -> list[str]:
    text = re.sub(
        r"\b(log|sign)(?:s|ed|ged|ned)?[ -]?(in|up)\b", r"\1\2", text, flags=re.IGNORECASE
    )
    text = re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", text)
    return [_singular(w) for w in re.findall(r"[a-z0-9']+", text.lower())]


def _resources(path: str) -> list[str]:
    return [
        word
        for segment in path.split("/")
        if segment and not segment.startswith("{")
        for word in _words(segment)
    ]


def _score(text: str, context: EndpointContext) -> int:
    words = _words(text)
    verb = next((w for w in words if w in VERB_METHODS), None)
    operation = context.operation
    if verb and operation.method not in VERB_METHODS[verb]:
        return 0
    nouns = {w for w in words if w not in VERB_METHODS and w not in STOP_WORDS}
    resources = _resources(operation.path)
    described = set(_words(f"{operation.summary or ''} {operation.operation_id or ''} {' '.join(operation.tags)}"))
    path_hits = nouns & set(resources)
    score = 3 * len(path_hits) + len(nouns & described)
    if verb in LOGIN_WORDS | {"signup", "register"}:
        aliases = {"login", "signin", "auth", "token", "session"} if verb in LOGIN_WORDS else {"register", "signup"}
        if aliases & (set(resources) | described):
            score += 6
        elif verb not in LOGIN_WORDS and {"user", "account"} & set(resources):
            score += 2  # "sign up" often means creating a user.
    if not score:
        return 0
    if resources and resources[-1] in nouns:
        score += 2
    item = operation.path.rstrip("/").endswith("}")
    wants_many = verb in ("list", "search") or "all" in text.lower().split()
    if operation.method == "GET":
        score += 1 if item != wants_many else 0
    elif operation.method == "POST":
        score += 0 if item else 1
    return score


def match_steps(
    description: str, contexts: list[EndpointContext]
) -> tuple[list[Match], list[str], list[str]]:
    """Returns (matches, unmatched step texts, notes about close calls)."""
    by_label = {c.label.lower(): c for c in contexts}
    matches, unmatched, notes = [], [], []
    for text in split_steps(description):
        is_login = bool(LOGIN_WORDS & set(_words(text)))
        if explicit := EXPLICIT.search(text):
            context = by_label.get(f"{explicit[1]} {explicit[2].rstrip('.')}".lower())
            if context is None:
                unmatched.append(text)
                continue
            matches.append(Match(context, text, is_login or "login" in context.operation.path))
            continue
        ranked = sorted(
            ((_score(text, c), c) for c in contexts),
            key=lambda pair: (-pair[0], len(pair[1].operation.path)),
        )
        if not ranked or ranked[0][0] == 0:
            unmatched.append(text)
            continue
        best_score, best = ranked[0]
        tied = [c.label for s, c in ranked[1:] if s == best_score]
        if tied:
            notes.append(f"{text!r} matched {best.label}; also possible: {', '.join(tied[:3])}")
        matches.append(Match(best, text, is_login))
    return matches, unmatched, notes


def _find_field(schema: Any, names: tuple[str, ...]) -> str | None:
    """Expression for the first of `names` in a response, looking one level in."""
    schema = flatten(schema)
    if schema_type(schema) == "array":
        inner = _find_field(schema.get("items"), names)
        return inner.replace("body", "body[0]", 1) if inner else None
    properties = schema.get("properties", {})
    for name in names:
        if name in properties:
            return f"body.{name}"
    for wrapper in ("data", "result", "items"):
        if wrapper in properties:
            inner = _find_field(properties[wrapper], names)
            if inner:
                return inner.replace("body", f"body.{wrapper}", 1)
    return None


def _id_variables(context: EndpointContext) -> dict[str, tuple[str, str]]:
    """Path parameter name to (resource, variable name)."""
    found = {}
    resource = "resource"
    for segment in context.operation.path.split("/"):
        if match := PATH_PARAMETER.fullmatch(segment):
            name = match[1]
            variable = f"{resource}_id" if name.lower() == "id" else variable_name(name)
            found[name] = (resource, variable)
        elif segment:
            resource = _resources(segment)[-1] if _resources(segment) else resource
    return found


def _provide(
    steps: list[StepSpec], matches: list[Match], resource: str, variable: str, notes: list[str]
) -> bool:
    """Make the latest earlier step about `resource` extract `variable`."""
    if any(variable in step.extract for step in steps):
        return True
    names = ("id", f"{resource}_id", f"{resource}Id", "uuid")
    for step, match in reversed(list(zip(steps, matches))):
        resources = _resources(match.context.operation.path)
        if not resources or resources[-1] != resource:
            continue
        if match.context.operation.method not in ("POST", "GET", "PUT"):
            continue
        expression = _find_field(match.context.success_schema, names)
        if expression is None:
            if match.context.operation.method != "POST":
                continue
            expression = "body.id"
            notes.append(f"Assumed {match.context.label} returns the new ID in body.id")
        step.extract[variable] = expression
        return True
    return False


def build_workflow(
    description: str, contexts: list[EndpointContext]
) -> tuple[TestCaseSpec, list[str]]:
    matches, unmatched, notes = match_steps(description, contexts)
    if unmatched:
        available = ", ".join(c.label for c in contexts[:30])
        raise ToolError(
            f"Could not match these steps to an endpoint: {'; '.join(map(repr, unmatched))}. "
            f"Write them as 'METHOD /path'. Endpoints include: {available}"
        )
    if not matches:
        raise ToolError("The description contains no steps")

    steps: list[StepSpec] = []
    token_available = False
    for number, match in enumerate(matches):
        context = match.context
        baseline: Baseline = build_baseline(context)

        for name, (resource, variable) in _id_variables(context).items():
            _provide(steps, matches[:number], resource, variable, notes)
            baseline.path[name] = placeholder(variable)

        if isinstance(baseline.body, dict):
            for name in baseline.body:
                # Shared so that signing up and logging in use the same account.
                if name.lower() in CREDENTIAL_FIELDS:
                    baseline.body[name] = placeholder(name.lower())
                    continue
                reference = re.fullmatch(r"(.+?)(?:_id|Id)", name)
                if reference:
                    resource = _singular(_words(reference[1])[-1])
                    if _provide(steps, matches[:number], resource, variable_name(name), notes):
                        declared = (baseline.body_schema or {}).get("properties", {})
                        kind = schema_type(flatten(declared.get(name)))
                        baseline.body[name] = (
                            placeholder(name)
                            if kind == "string"
                            else f"{{{{{variable_name(name)}|json}}}}"
                        )

        # Send the token unless the spec marks the endpoint as public.
        public = not context.secured and context.operation.security is not None
        if token_available and not public and not match.is_login:
            baseline.headers["Authorization"] = "Bearer {{auth_token}}"

        step = StepSpec(
            name=f"{number + 1}. {match.text}",
            endpoint_id=context.endpoint_id,
            request=baseline.request(use_auth=not match.is_login),
            assertions=[success_status(context), *body_assertions(context)],
        )
        if match.is_login:
            expression = _find_field(context.success_schema, TOKEN_FIELDS)
            if expression:
                step.extract["auth_token"] = expression
                token_available = True
            else:
                notes.append(f"No token found in the response of {context.label}")
        steps.append(step)

    case = TestCaseSpec(
        api_id=contexts[0].api_id,
        name=f"Workflow: {' '.join(description.split())[:120]}",
        description=description,
        test_type="happy_path",
        priority="high",
        steps=steps,
    )
    return case, notes
