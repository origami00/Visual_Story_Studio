"""Verify the proposed native rename contract with Python and jsonschema."""

import json
import re
from copy import deepcopy
from pathlib import Path

from jsonschema import Draft202012Validator


def strict_object(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError(f"Duplicate JSON member: {name}")
        result[name] = value
    return result


def with_field(request, path, value):
    example = deepcopy(request)
    container = example
    for key in path[:-1]:
        container = container[key]
    container[path[-1]] = value
    return example


def main():
    contract_dir = Path(__file__).resolve().parent
    root = contract_dir.parents[2]
    schema = json.loads(
        (contract_dir / "document-rename-v1.schema.json").read_text(encoding="utf-8"),
        object_pairs_hook=strict_object,
    )
    Draft202012Validator.check_schema(schema)
    definitions = schema["$defs"]
    validators = {
        name: Draft202012Validator(
            {"$schema": schema["$schema"], "$defs": definitions, "$ref": "#/$defs/" + name}
        )
        for name in ("request", "renameResult", "reply", "recovery")
    }

    request = schema["examples"][0]
    document = (root / "docs/development/P0-05-NATIVE-COMMAND-CONTRACT.md").read_text(encoding="utf-8")
    examples = re.findall(r"```json\s*\n(.*?)\n```", document, flags=re.DOTALL)
    if len(examples) != 1 or json.loads(examples[0], object_pairs_hook=strict_object) != request:
        raise ValueError("The published Markdown request differs from the schema example.")

    cases = [
        ("published request", "request", request, True),
        ("null transport", "request", with_field(request, ["transport"], None), True),
        ("null metadata", "request", with_field(request, ["transport"], {"timestamp_ms": None}), True),
        ("integer limits", "request", with_field(request, ["transport"], {
            "timestamp_ms": 2**64 - 1, "retry_count": 2**32 - 1
        }), True),
    ]
    invalid = [
        (["schema_version"], 2), (["command_type"], "document.delete"),
        (["payload", "expected_revision"], 0), (["payload", "expected_revision"], 2**53),
        (["payload", "expected_revision"], True), (["payload", "expected_revision"], "1"),
        (["payload", "title"], ""), (["payload", "title"], "a\x00b"),
        (["payload", "title"], "a" * 4097), (["payload", "extra"], "x"),
        (["payload", "session_id"], ""), (["transport"], []),
        (["transport"], {"retry_count": -1}), (["transport"], {"retry_count": 2**32}),
        (["transport"], {"timestamp_ms": 2**64}), (["transport"], {"actor": "me"}),
    ]
    for key in ("actor", "source", "registration_id", "generation", "database_path"):
        invalid.append(([key], "self-reported"))
    for path, value in invalid:
        cases.append(("invalid " + ".".join(path), "request", with_field(request, path, value), False))

    missing = deepcopy(request)
    del missing["command_id"]
    cases.append(("missing command ID", "request", missing, False))
    # The Rust example test covers the stricter UTF-8 byte limit on this same input.
    cases.append(("character length only", "request", with_field(request, ["payload", "title"], "字" * 1366), True))

    cases.extend([
        ("integer value only", "request", with_field(request, ["payload", "expected_revision"], 1.0), True),
        ("whitespace is a string", "request", with_field(request, ["payload", "title"], "   "), True),
    ])

    result = definitions["renameResult"]["examples"][0]
    reply = {"result_json": json.dumps(result, ensure_ascii=False), "result_schema_version": 1, "replayed": False}
    cases.extend([
        ("published result", "renameResult", result, True),
        ("unknown result field", "renameResult", dict(result, extra="x"), False),
        ("execution reply", "reply", reply, True),
        ("outer reply shape only", "reply", dict(reply, result_json="not-json"), True),
        ("decoded sealed result", "renameResult", json.loads(reply["result_json"], object_pairs_hook=strict_object), True),
        ("receipt miss", "recovery", None, True),
        ("receipt hit", "recovery", dict(reply, replayed=True), True),
        ("non-replayed recovery hit", "recovery", reply, False),
        ("wrong result version", "reply", dict(reply, result_schema_version=2), False),
    ])
    for description, fragment, value, expected in cases:
        if validators[fragment].is_valid(value) != expected:
            raise ValueError(f"Unexpected verdict for {description} in {fragment}.")
    for raw in ('{"title":"first","title":"second"}', "not-json"):
        try:
            json.loads(raw, object_pairs_hook=strict_object)
        except ValueError:
            continue
        raise ValueError("Invalid raw JSON passed strict decoding.")
    accepted = sum(1 for _, _, _, expected in cases if expected)
    print(f"PASS: Markdown example, Draft 2020-12 metaschema and {len(cases)} cases "
          f"({accepted} accepted, {len(cases) - accepted} rejected) and 2 raw JSON rejections.")


if __name__ == "__main__":
    main()
