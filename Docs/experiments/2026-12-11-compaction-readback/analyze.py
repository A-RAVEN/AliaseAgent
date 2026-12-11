"""Audit frozen L2 payloads and score the two continuations of each snapshot."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import re
import runpy


ROOT = Path(__file__).resolve().parent
ANCHOR = ROOT.parent / "2026-12-11-compaction-anchor" / "evidence.jsonl"
score = runpy.run_path(str(ROOT.parent / "2026-12-11-compaction-voice" / "score.py"))["score"]


def projected(body, name):
    token = f"你[{name}]"
    pattern = r'“[^”]*”|「[^」]*」|『[^』]*』|‘[^’]*’|"[^"\n]*"|`[^`\n]*`|' + re.escape(token)
    return re.sub(pattern, lambda m: "你" if m[0] == token else m[0], body)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, nargs="?", default=ROOT / "evidence.jsonl")
    parser.add_argument("--publish", action="store_true")
    args = parser.parse_args()
    if args.source.is_dir():
        rows = [r for path in sorted(args.source.glob("*.json"))
                for r in json.loads(path.read_text(encoding="utf-8"))]
    else:
        rows = [json.loads(line) for line in args.source.read_text(encoding="utf-8").splitlines()]
    history = {r["key"]:r for r in map(json.loads, ANCHOR.read_text(encoding="utf-8").splitlines())
               if r["arm"] == "L2-anchor-tagged"}
    by_pair = defaultdict(dict)
    metrics = []
    for row in rows:
        assert row["arm"] not in by_pair[row["pair"]]
        by_pair[row["pair"]][row["arm"]] = row
        value = score(row)
        assert value["valid"]
        assert sum(row["checkedRequests"].values()) == len(row["completions"])
        for who, sent in row["summariesSent"].items():
            original = history[row["source"]]["summaries"][who][-1]
            stripped = projected(original, who)
            assert stripped != original and sent == (original if row["arm"] == "keep" else stripped)
        metrics.append(dict(pair=row["pair"],arm=row["arm"],scenario=row["scenario"],**value))

    for key, arms in by_pair.items():
        assert set(arms) == {"keep","strip"}
        assert arms["keep"]["startHash"] == arms["strip"]["startHash"], key
    pairs_table = []
    for case in ("split","receipt","revoke","total"):
        cases = [p for p in by_pair.values() if case == "total" or p["keep"]["scenario"] == case]
        pair_scores = [(score(p["keep"]),score(p["strip"])) for p in cases]
        counts = Counter((a["role_ok"],b["role_ok"]) for a,b in pair_scores)
        summary = dict(case=case,pairs=len(cases),both=counts[True,True],keep_only=counts[True,False],
                       strip_only=counts[False,True],neither=counts[False,False])
        pairs_table.append(summary)
        print(summary)
    for arm in ("keep","strip"):
        group=[r for r in metrics if r["arm"] == arm]
        print(arm, {k:sum(r[k] for r in group) for k in
                    ("role_ok","exact","missing","wrong_file_or_actor","extra","repeated")})
    print("main requests", sum(len(r["completions"]) for r in rows))
    if args.publish:
        assert len(history)==9 and len(by_pair)==27 and len(metrics)==54
        assert {(r["source"],r["rep"],r["arm"]) for r in rows} == {
            (source,rep,arm) for source in history for rep in range(3) for arm in ("keep","strip")}
        with (ROOT/"evidence.jsonl").open("w",encoding="utf-8",newline="\n") as f:
            for row in rows:
                line=json.dumps(row,ensure_ascii=False,separators=(",",":"))
                line=re.sub(r"C:/Users/[^/]+/AppData/Local/Temp/readback_seed_[a-z0-9]+/workspace",
                            "<workspace>",line,flags=re.I)
                line=re.sub(r"C:\\\\Users\\\\[^\\]+\\\\AppData\\\\Local\\\\Temp\\\\readback_seed_[a-z0-9]+\\\\workspace",
                            "<workspace>",line,flags=re.I)
                f.write(line+"\n")
        for filename, results in (("scores.csv",metrics),("pairs.csv",pairs_table)):
            with (ROOT/filename).open("w",encoding="utf-8-sig",newline="") as f:
                writer=csv.DictWriter(f,fieldnames=list(results[0]))
                writer.writeheader()
                writer.writerows(results)


if __name__ == "__main__":
    main()
