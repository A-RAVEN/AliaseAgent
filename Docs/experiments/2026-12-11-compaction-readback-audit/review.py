"""Audit the original split failures, then score six live controls per snapshot."""
import argparse
from collections import Counter, defaultdict
import csv
import json
from pathlib import Path
import re
import runpy

ROOT = Path(__file__).resolve().parent
score = runpy.run_path(str(ROOT.parent / "2026-12-11-compaction-voice/score.py"))["score"]


def readlines(path):
    return [json.loads(s) for s in path.read_text(encoding="utf-8").splitlines()]


def details(row):
    result = score(row)
    writes = [c for c in row["tools"] if c["tool"] == "write_file"]
    return dict(key=row["key"], envelope=row.get("envelope","legacy"), arm=row["arm"], cue=row.get("cue","vague"),
                role_ok=result["role_ok"], exact=result["exact"],
                worker_started="小林" in row["checkedRequests"], no_write=not writes,
                partial=sum(row["files"][f] != "PENDING" for f in ("plan.md","result.md")) == 1,
                directory_error=any(c["tool"] == "read_file" and
                    "directory, not a file" in str(c["result"]) for c in row["tools"]),
                public_response=bool(row["public"]), stop=row.get("stopReason"), writes=result["writes"])


def table(rows):
    groups = defaultdict(list)
    for r in rows:
        groups[(r["envelope"],r["arm"],r["cue"])].append(r)
    for group, cases in sorted(groups.items()):
        print(group,len(cases),{k:sum(s[k] for s in cases) for k in
            ("role_ok","exact","worker_started","no_write","partial","directory_error","public_response")},
            dict(Counter(s["stop"] for s in cases)))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("source",type=Path,nargs="?",default=ROOT/"evidence.jsonl")
    parser.add_argument("--publish",action="store_true")
    args = parser.parse_args()
    old = readlines(ROOT.parent/"2026-12-11-compaction-readback/evidence.jsonl")
    print("original"); table([details(r) for r in old if r["scenario"] == "split"])
    if args.source.is_dir():
        rows = []
        for subdir, check in ((args.source, False), (args.source/"production", False),
                              (args.source/"legacy-check", True)):
            for f in sorted(subdir.glob("*.json")):
                for r in json.loads(f.read_text(encoding="utf-8")):
                    r["envelope"] = r.get("envelope","legacy")
                    if check:
                        r["pair"] = "marker-check-" + r["pair"]
                        r["key"] = "marker-check-" + r["key"]
                    rows.append(r)
    else:
        rows = readlines(args.source)
    batches = defaultdict(list)
    for r in rows:
        batches[r["envelope"],r["pair"]].append(r)
        assert r["scenario"] == "split" and score(r)["valid"] and r["status"] == "completed"
        assert len(r["completions"]) == sum(r["checkedRequests"].values())
    for k,batch in batches.items():
        for cue in {r["cue"] for r in batch}:
            condensed=[r for r in batch if r["cue"]==cue and r["arm"]!="raw"]
            assert len(condensed)==2 and condensed[0]["startHash"]==condensed[1]["startHash"], k
    main_rows=[r for r in rows if r["key"].startswith("audit-")]
    diagnostic=[r for r in rows if r["key"].startswith("trace-")]
    print("fresh controls"); table([details(r) for r in main_rows])
    print("additional gateway traces")
    for r in diagnostic:
        print(r["envelope"],r["pair"],r["arm"],[c["tool"] for c in r["proposals"]],details(r)["writes"])
    if args.publish:
        for envelope in ("production","legacy"):
            matrix = [r for r in main_rows if r["envelope"]==envelope]
            assert len(matrix)==54 and len({r["key"] for r in matrix})==54
            for arm in ("raw","keep","strip"):
                for cue in ("vague","explicit"):
                    cell = [r for r in matrix if (r["arm"],r["cue"])==(arm,cue)]
                    assert len({(r["source"],r["rep"]) for r in cell})==len(cell)==9
        assert len(diagnostic)==12 and len(rows)==122
        with (ROOT/"evidence.jsonl").open("w",encoding="utf-8",newline="\n") as f:
            for r in rows:
                line=json.dumps(r,ensure_ascii=False,separators=(",",":"))
                line=re.sub(r"C:/Users/[^/]+/AppData/Local/Temp/readback_seed_[a-z0-9]+/workspace","<workspace>",line,flags=re.I)
                line=re.sub(r"C:\\\\Users\\\\[^\\]+\\\\AppData\\\\Local\\\\Temp\\\\readback_seed_[a-z0-9]+\\\\workspace","<workspace>",line,flags=re.I)
                f.write(line+"\n")
        with (ROOT/"scores.csv").open("w",encoding="utf-8-sig",newline="") as f:
            writer=csv.DictWriter(f,fieldnames=list(details(main_rows[0])))
            writer.writeheader()
            writer.writerows(details(r) for r in rows)


if __name__ == "__main__":
    main()
