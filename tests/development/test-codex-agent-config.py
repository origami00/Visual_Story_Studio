"""Check the repository's VSS custom Agent contract without Codex or credentials."""

from collections import Counter
from pathlib import Path
import re
import sys
import tomllib


ROOT = Path(__file__).resolve().parents[2]
MODEL = {
    "Astra": {("gpt-6.2-astra", "high"), ("gpt-6-astra", "high")},
    "Sol": {("gpt-6.2-sol", "medium"), ("gpt-6.1-sol", "medium")},
    "Terra": {("gpt-6.1-terra", "medium")},
    "Luna": {("gpt-6-luna", "low")},
}
ALLOWED_MODELS = {model for options in MODEL.values() for model, _ in options}
DEFAULT_MODEL = {
    "Astra": ("gpt-6.2-astra", "high"),
    "Sol": None,
    "Terra": ("gpt-6.1-terra", "medium"),
    "Luna": ("gpt-6-luna", "low"),
}
DISABLED = dict.fromkeys(
    ("apps", "plugins", "memories", "request_permissions_tool"), False
)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def main():
    roster = ROOT / "docs/development/AGENT_ROSTER.md"
    rows = re.findall(
        r"^\|\s*([A-I]\d{2})\s*\|[^|]+\|\s*([^|]+?)\s*\|[^|]+\|\s*(Astra|Sol|Terra|Luna)\s*\|$",
        roster.read_text(encoding="utf-8"),
        flags=re.MULTILINE,
    )
    role_ids = Counter(role for role, _, _ in rows)
    require(len(rows) == len(role_ids) == 30, "Expected 30 unique roster entries")
    require(
        set(role[0] for role in role_ids) == set("ABCDEFGHI"),
        "Expected all nine departments",
    )

    directory = ROOT / ".codex/agents"
    expected = {f"vss_{role.lower()}.toml" for role in role_ids}
    actual = {path.name for path in directory.glob("*.toml")}
    require(
        actual == expected,
        f"Incorrect role file set: missing={sorted(expected-actual)}, extra={sorted(actual-expected)}",
    )
    for role, title, model in rows:
        name = f"vss_{role.lower()}"
        with (directory / f"{name}.toml").open("rb") as handle:
            config = tomllib.load(handle)
        require(
            set(config) == {
                "name", "description", "model", "model_reasoning_effort",
                "developer_instructions", "features",
            },
            f"{role}: unexpected or missing custom Agent fields",
        )
        require(config["name"] == name, f"{role}: wrong registered name")
        require(
            isinstance(config["description"], str)
            and config["description"].startswith(f"{role} {title}。"),
            f"{role}: description does not identify the registered role",
        )
        require(
            (config["model"], config["model_reasoning_effort"]) in MODEL[model]
            and (DEFAULT_MODEL[model] is None or (config["model"], config["model_reasoning_effort"]) == DEFAULT_MODEL[model]),
            f"{role}: default model or reasoning effort changed from task-specialized default mapping",
        )
        instructions = config["developer_instructions"]
        require(
            isinstance(instructions, str)
            and all(term in instructions for term in (role, "AGENTS.md", "允许路径", "输出")),
            f"{role}: developer instructions must include scope and deliverables",
        )
        require(
            config["features"] == DISABLED
            and all(value is False for value in config["features"].values()),
            f"{role}: tool capability defaults changed",
        )

    with (ROOT / ".codex/config.toml").open("rb") as handle:
        project = tomllib.load(handle)
    require(
        project == {
            "sandbox_mode": "read-only",
            "approval_policy": "never",
            "allow_login_shell": False,
            "web_search": "disabled",
            "agents": {"max_concurrent_threads_per_session": 12, "max_depth": 1},
        }
        and project["allow_login_shell"] is False
        and all(type(limit) is int for limit in project["agents"].values()),
        "Project Agent defaults changed; review approval, sandbox and dispatch limits",
    )
    sol_defaults = [tomllib.loads((directory / f"vss_{role.lower()}.toml").read_text(encoding="utf-8"))["model"] for role, _, model in rows if model == "Sol"]
    require(sol_defaults.count("gpt-6.1-sol") == 8, "Expected eight Sol roles defaulting to GPT-6.1 Sol")
    require(sol_defaults.count("gpt-6.2-sol") == 7, "Expected seven Sol roles defaulting to GPT-6.2 Sol after frontend design reassignment")
    astra_defaults = [tomllib.loads((directory / f"vss_{role.lower()}.toml").read_text(encoding="utf-8"))["model"] for role, _, model in rows if model == "Astra"]
    require(astra_defaults.count("gpt-6.2-astra") == 12, "Expected twelve Astra roles including all five frontend design roles")
    design_roles = {"D01", "D04", "I01", "I02", "I03"}
    for role in design_roles:
        config = tomllib.loads((directory / f"vss_{role.lower()}.toml").read_text(encoding="utf-8"))
        require(config["model"] == "gpt-6.2-astra", f"{role}: all frontend design roles must use GPT-6.2 Astra")
    for role in ("D02", "D03"):
        config = tomllib.loads((directory / f"vss_{role.lower()}.toml").read_text(encoding="utf-8"))
        require("GPT-6.2 Astra" in config["developer_instructions"], f"{role}: frontend implementation must follow GPT-6.2 Astra design authority")
    require(len(ALLOWED_MODELS) == 6, "Expected exactly six selectable model IDs across the model pool")
    print("PASS: 30 role files, nine departments, six-model pool, dual-Sol defaults and GPT-6.2 Astra frontend-design ownership, task-specialized defaults and model/effort mapping and project defaults")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"FAIL: {error}")
