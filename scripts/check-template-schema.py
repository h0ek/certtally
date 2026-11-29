import json
from pathlib import Path

from jsonschema import Draft202012Validator


root = Path(__file__).resolve().parents[1] / "templates"
validators = {}
for version in (1, 2):
    path = root / "schema" / f"pack-v{version}.schema.json"
    schema = json.loads(path.read_text(encoding="utf-8"))
    Draft202012Validator.check_schema(schema)
    validators[version] = Draft202012Validator(
        schema, format_checker=Draft202012Validator.FORMAT_CHECKER
    )

packs = sorted(
    pack
    for directory in ("certifications", "activities", "examples")
    for pack in (root / directory).rglob("*.json")
)
if not packs:
    raise SystemExit("No template packs found.")
for path in packs:
    relative = path.relative_to(root)
    document = json.loads(path.read_text(encoding="utf-8"))
    version = document.get("schema_version") if isinstance(document, dict) else None
    if type(version) is not int or version not in validators:
        raise SystemExit(f"{str(relative)!r} has an unsupported template pack schema.")
    error = next(validators[version].iter_errors(document), None)
    if error:
        location = [*error.absolute_path]
        raise SystemExit(
            f"{str(relative)!r} at {location!r} failed the {error.validator!r} constraint."
        )
print(f"Validated {len(packs)} source and example template packs against JSON Schema.")
