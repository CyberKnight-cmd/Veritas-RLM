"""Schema validation for every contract file (contracts/*.schema.json)."""
import json
from functools import cache
from pathlib import Path

from jsonschema import Draft202012Validator

ROOT = Path(__file__).parent


@cache
def _validator(schema_name: str) -> Draft202012Validator:
    return Draft202012Validator(json.loads((ROOT / f"{schema_name}.schema.json").read_text()))


def validate_obj(obj: dict, schema_name: str) -> None:
    err = next(_validator(schema_name).iter_errors(obj), None)
    if err:
        raise ValueError(f"{schema_name}: {err.message} at {list(err.absolute_path)}")


def validate_jsonl(path: Path, schema_name: str) -> int:
    n = 0
    for n, line in enumerate(Path(path).open(encoding="utf-8"), 1):
        try:
            validate_obj(json.loads(line), schema_name)
        except (ValueError, json.JSONDecodeError) as e:
            raise ValueError(f"{path}:{n}: {e}") from e
    return n
