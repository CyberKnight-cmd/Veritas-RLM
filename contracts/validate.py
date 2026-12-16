"""Validate records against the JSON schemas in contracts/.

Every Member B stage calls these before writing a line, so a bad record fails
loudly at the producer instead of confusing the consumer.

    validate_obj(record, "pages")              # raises ValueError
    n = validate_jsonl(path, "facts")          # returns line count, raises ValueError naming the line
"""

from __future__ import annotations

import json
from functools import cache
from pathlib import Path

from jsonschema import Draft202012Validator

SCHEMA_DIR = Path(__file__).resolve().parent


@cache
def _validator(schema_name: str) -> Draft202012Validator:
    path = SCHEMA_DIR / f"{schema_name}.schema.json"
    if not path.is_file():
        raise ValueError(f"unknown schema {schema_name!r}: {path} does not exist")
    schema = json.loads(path.read_text(encoding="utf-8"))
    Draft202012Validator.check_schema(schema)
    return Draft202012Validator(schema, format_checker=Draft202012Validator.FORMAT_CHECKER)


def _first_error(obj: object, schema_name: str) -> str | None:
    errors = sorted(_validator(schema_name).iter_errors(obj), key=lambda e: [str(p) for p in e.absolute_path])
    if not errors:
        return None
    err = errors[0]
    where = "/".join(str(p) for p in err.absolute_path) or "<root>"
    return f"{where}: {err.message}"


def validate_obj(obj: dict, schema_name: str) -> None:
    """Raise ValueError if obj does not match contracts/{schema_name}.schema.json."""
    msg = _first_error(obj, schema_name)
    if msg:
        raise ValueError(f"{schema_name}: {msg}")


def validate_jsonl(path: Path | str, schema_name: str) -> int:
    """Validate every line of a JSONL file. Returns the line count.

    Raises ValueError naming the 1-based line number of the first bad line
    (invalid JSON, a blank line, or a schema violation).
    """
    count = 0
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, start=1):
            try:
                obj = json.loads(line)
            except json.JSONDecodeError as e:
                raise ValueError(f"{path}: line {n}: invalid JSON: {e.msg}") from None
            msg = _first_error(obj, schema_name)
            if msg:
                raise ValueError(f"{path}: line {n}: {msg}")
            count += 1
    return count
