"""Synchronize the documented OpenSpec cases. Never read app data or test results."""
import argparse
from collections import defaultdict
import hashlib
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
DOCS = ROOT / "Docs/Regression"
HEAD = re.compile(r"^(#{2,4})\s+(.*\S)\s*$")
SCENARIO = re.compile(r"^Scenario:\s*(.+)$")
REQ = re.compile(r"^Requirement:\s*(.+)$")


def digest(s):
    return hashlib.sha256(s.encode("utf-8")).hexdigest()[:16]


def read_cases(path):
    """Preserve every WHEN, THEN, AND, example and continuation in source order."""
    lines = path.read_text(encoding="utf-8-sig").splitlines()
    req = section = ""
    in_code = False
    headers = []
    for i, line in enumerate(lines):
        if line.lstrip().startswith(("```", "~~~")):
            in_code = not in_code
        m = HEAD.match(line)
        if not in_code and m:
            headers.append((i, len(m[1]), m[2]))
    headers.append((len(lines), 0, ""))
    for k, (i, depth, title) in enumerate(headers[:-1]):
        if depth == 2:
            section, req = title.split()[0], ""
        elif depth == 3 and (r := REQ.match(title)):
            req = r[1].strip()
        elif depth == 4 and (s := SCENARIO.match(title)):
            body = "\n".join(lines[i + 1:headers[k + 1][0]]).strip()
            if not req or "WHEN" not in body or "THEN" not in body:
                raise ValueError(f"{path}:{i+1} 场景缺需求或操作判据")
            yield req, s[1].strip(), body, section


def sources(root):
    # Only the two declared spec locations. No archive, source, logs or workspace walk.
    main = sorted((root / "openspec/specs").glob("*/spec.md"))
    delta = sorted((root / "openspec/changes").glob("*/specs/*/spec.md"))
    if not main:
        raise ValueError("缺少主规格")
    return main, delta


def generate(root=ROOT):
    main, delta = sources(root)
    rows, stats, seen = defaultdict(dict), defaultdict(int), {}
    for f in main + delta:
        cap = f.parent.name
        src = "主规格" if f in main else f.parents[2].name
        count = 0
        for req, title, body, kind in read_cases(f):
            count += 1
            key = "S-" + digest("\n".join([cap, req, title]))
            variant = digest(body)
            if key in seen and seen[key] != (cap, req, title):
                raise ValueError(f"编号冲突 {key}")
            seen[key] = cap, req, title
            group = rows[cap].setdefault(key, {})
            data = group.setdefault(variant, [body, []])
            if data[0] != body or src in data[1]:
                raise ValueError(f"重复或冲突 {key} {src}")
            data[1].append(src if src == "主规格" else f"{src} ({kind})")
            stats[cap, src == "主规格"] += 1
        if not count and ("#### Scenario" in f.read_text(encoding="utf-8-sig") or f in main):
            raise ValueError(f"未识别场景 {f}")
        rows[cap]
    result = {}
    index = ["# 规格用例目录", "", "由 scripts/sync_regression_cases.py 维护。先读 [执行规则](README.md)。禁止额外采集对话数据。主规格与增量均列出，完全相同的场景共享编号。不同判据逐版本保留，先确认目标构建适用版本。", "", "| 能力 | 主规格场景 | 在途场景 | 去重后版本 |", "| --- | ---: | ---: | ---: |"]
    total = 0
    for cap in sorted(rows):
        doc = [f"# {cap}", "", "[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。", ""]
        count = 0
        for key, versions in rows[cap].items():
            _, req, title = seen[key]
            for rev, (body, labels) in versions.items():
                count += 1
                doc.extend([f"### {key}.{rev} {title}", "", f"**{req}** · {' / '.join(labels)}", "", body, ""])
        index.append(f"| [{cap}](cases/{cap}.md) | {stats[cap, True]} | {stats[cap, False]} | {count} |")
        result[f"cases/{cap}.md"] = "\n".join(doc)
        total += count
    index.append(f"| **合计** | {sum(v for (_,m),v in stats.items() if m)} | {sum(v for (_,m),v in stats.items() if not m)} | {total} |")
    result["specs.md"] = "\n".join(index) + "\n"
    return result


def sync(check):
    result = generate()
    changes = []
    for name, content in result.items():
        path = DOCS / name
        if not path.exists() or path.read_text(encoding="utf-8") != content:
            changes.append(name)
            if not check:
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content, encoding="utf-8", newline="\n")
    orphan = [p.name for p in (DOCS / "cases").glob("*.md") if f"cases/{p.name}" not in result]
    if orphan:
        print("旧能力仍需显式映射，不自动删除", orphan)
    if changes:
        print("待同步" if check else "已同步", len(changes), "份文档", ", ".join(changes[:6]))
    print(result["specs.md"].splitlines()[-1])
    return int(bool(orphan or (check and changes)))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="read-only comparison")
    sys.exit(sync(parser.parse_args().check))
