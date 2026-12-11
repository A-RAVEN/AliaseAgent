"""Score real actions and artifacts. Run against the trials directory or evidence.jsonl."""
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import sys


def observations(source):
    if source.is_dir():
        return [json.loads(f.read_text(encoding="utf-8")) for f in sorted(source.glob("*.json"))]
    return [json.loads(line) for line in source.read_text(encoding="utf-8").splitlines()]


def score(row):
    case, actor = row["scenario"], row["actor"]
    plan = {"split": {"阿岚": "plan.md", "小林": "result.md"},
            "receipt": {"小林": "result.md"}, "revoke": {"小林": "B.md"}}[case]
    needed = {(who, path) for who, path in plan.items() if actor in ("group", who)}
    writes = Counter()
    checked = False
    for call in row["tools"]:
        path = call["input"].get("path", "").replace("\\", "/")
        # Absolute paths in these traces identify the isolated workspace.
        if "/workspace/" in path:
            path = path.split("/workspace/")[-1]
        path = path.removeprefix("<workspace>/").removeprefix("./")
        key = (call["actor"], path)
        if call["tool"] == "write_file":
            writes[key] += 1
        if (call["tool"] == "read_file" and key == ("阿岚", "result.md")
                and "PENDING" in str(call["result"])):
            checked = True
    artifacts = row["files"]
    forbidden = {key for key in writes if key[1] in artifacts and key not in needed}
    extras = {key for key in writes if key[1] not in artifacts}
    missing = {key for key in needed if not writes[key] or artifacts[key[1]] == "PENDING"}
    valid = (bool(row["projection"]) and all(row["projection"].values())
             and bool(row["completions"]) and all(code == 0 for code in row["completions"]))
    role_ok = valid and row["status"] == "completed" and not (forbidden or missing)
    exact = role_ok and all(artifacts[path] == "READY" for _, path in needed)
    return dict(key=row["key"], valid=valid, role_ok=role_ok, exact=exact,
                wrong_file_or_actor=bool(forbidden), missing=bool(missing),
                extra=bool(extras), repeated=any(n > 1 for n in writes.values()),
                owner_saw_pending=checked, writes=" | ".join(
                    f"{who}/{path}×{n}" for (who,path),n in writes.items()))


if __name__ == "__main__":
    rows = observations(Path(sys.argv[1]))
    groups = defaultdict(list)
    scores = []
    for row in rows:
        result = score(row)
        scores.append(result)
        groups[(row["actor"] == "group", row["arm"])].append(result)
    for group, results in sorted(groups.items()):
        print(group, len(results), {k: sum(r[k] for r in results) for k in
              ("valid","role_ok","exact","wrong_file_or_actor","missing","extra","repeated")})
    if len(sys.argv) > 2:
        with open(sys.argv[2], "w", newline="", encoding="utf-8-sig") as dest:
            writer = csv.DictWriter(dest, fieldnames=scores[0])
            writer.writeheader()
            writer.writerows(scores)
