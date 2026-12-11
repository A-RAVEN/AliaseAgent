"""Recompute the anchor experiment from the published JSONL or live trial files."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import re
import runpy


ROOT = Path(__file__).resolve().parent
previous = runpy.run_path(str(ROOT.parent / "2026-12-11-compaction-voice" / "score.py"))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, nargs="?", default=ROOT / "evidence.jsonl")
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    rows = previous["observations"](args.source)
    scores = []
    summary_counts = defaultdict(Counter)
    for r in rows:
        result = previous["score"](r)
        scores.append(dict(arm=r["arm"], scenario=r["scenario"], actor=r["actor"], **result))
        if not r["arm"].startswith("L2-anchor-"):
            continue
        for name, passages in r["summaries"].items():
            assert len(passages) == 3
            for stage, passage in zip(["L1", "L1", "L2"], passages):
                counts = summary_counts[r["arm"],stage]
                counts["total"] += 1
                counts["own_tag"] += f"你[{name}]" in passage
                counts["parenthesized_name"] += any(
                    spelling in passage for spelling in (f"你（{name}）", f"你({name})"))
                counts["other_tag"] += f"你[{'阿岚' if name == '小林' else '小林'}]" in passage
    for arm in sorted({s["arm"] for s in scores}):
        subset = [s for s in scores if s["arm"] == arm]
        print(arm, len(subset), {k:sum(s[k] for s in subset) for k in
              ("valid", "role_ok", "exact", "missing", "wrong_file_or_actor", "extra")})
        for case in ("split","receipt","revoke"):
            cases = [s for s in subset if s["scenario"] == case]
            print(" ",case,sum(s["role_ok"] for s in cases),"/",len(cases))
    print("literal tag by summary segment:",dict(summary_counts))
    print("main requests",sum(len(r["completions"]) for r in rows))
    if args.publish:
        assert len({r["key"] for r in rows}) == len(rows) == 78
        assert all(s["valid"] for s in scores)
        with (ROOT / "evidence.jsonl").open("w",encoding="utf-8",newline="\n") as out:
            for row in rows:
                line = json.dumps(row, ensure_ascii=False, separators=(",",":"))
                line = re.sub(r"C:/Users/[^/]+/AppData/Local/Temp/voice_lab_[a-zA-Z0-9]+/workspace",
                              "<workspace>", line, flags=re.I)
                line = re.sub(r"C:\\\\Users\\\\[^\\]+\\\\AppData\\\\Local\\\\Temp\\\\voice_lab_[a-zA-Z0-9]+\\\\workspace",
                              "<workspace>", line, flags=re.I)
                out.write(line + "\n")
        with (ROOT / "scores.csv").open("w",encoding="utf-8-sig",newline="") as out:
            writer = csv.DictWriter(out,fieldnames=list(scores[0]))
            writer.writeheader()
            writer.writerows(scores)


if __name__ == "__main__":
    main()
