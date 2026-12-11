"""Reuse editor and reviewer templates and report evidence for one group trigger."""

import subprocess
import time

from uuid import uuid4

from common import ManagementError, client, emit, parser, sample_request


def inspect(call, report, timeout):
    key = {"groupId": report["groupId"], "clientSendId": report["clientSendId"]}
    deadline = time.monotonic() + timeout
    while (remaining := deadline - time.monotonic()) > 0:
        try:
            result = call("group.task.get", **key, timeout=remaining)
        except subprocess.TimeoutExpired:
            break
        report["chain"] = result
        if result["status"] not in ("unknown", "accepted", "running"):
            for field in ("steps", "routingDecisions", "publicMessages", "toolSummaries"):
                report[field] = list(result[field])
            cursor = result.get("nextCursor")
            while cursor is not None:
                page = call("group.task.get", **key, cursor=cursor)
                for field in ("steps", "routingDecisions", "publicMessages", "toolSummaries"):
                    report[field].extend(page[field])
                cursor = page.get("nextCursor")
            reviewer = report["reviewerMemberId"]
            report["failedSteps"] = [s for s in report["steps"] if s["status"] == "failed"]
            routed = any(r["ownerMemberId"] == report["ownerMemberId"]
                         and reviewer in r["selectedMemberIds"] and not r["fallback"]
                         for r in report["routingDecisions"])
            read = any(t["memberId"] == reviewer and t["toolName"] == "read_file"
                       and t["status"] == "done" for t in report["toolSummaries"])
            replied = any(m["author"] == reviewer for m in report["publicMessages"])
            if result["status"] != "completed":
                report["status"] = "failed"
            elif routed and read and replied:
                report["status"] = "completed"
            else:
                report.update(status="incomplete", error="Missing reviewer routing, file read, or reply")
            return
        time.sleep(min(0.25, max(0, deadline - time.monotonic())))
    report["status"] = "timeout"


def run(args):
    call = client(args)
    report = {"status": "failed"}
    try:
        text = sample_request(args) + " 请把审稿结论发在群里。"
        catalog = call("template.list")
        templates = {item["name"] for item in catalog["templates"]}
        if args.editor not in templates or args.reviewer not in templates:
            raise ValueError("Both existing templates are required")
        group = call("group.create", title=args.title, workspace=str(args.workspace.resolve()),
                     reactionsEnabled=True, parallelEnabled=False, maxRounds=1)["group"]
        report["groupId"] = group_id = group["id"]
        ids = {}
        for role, template in (("主编", args.editor), ("审稿员", args.reviewer)):
            result = call("group.member.add", groupId=group_id, name=role, templateName=template)
            ids[role] = result["member"]["id"]
        report["ownerMemberId"] = ids["主编"]
        report["reviewerMemberId"] = ids["审稿员"]
        call("group.update", groupId=group_id, ownerMemberId=ids["主编"])
        report["clientSendId"] = str(uuid4())
        report["accepted"] = call("group.send", groupId=group_id, text=text, clientSendId=report["clientSendId"])
        report["triggerSeq"] = report["accepted"]["triggerSeq"]
        inspect(call, report, args.timeout)
    except (ManagementError, OSError, ValueError) as error:
        report.update(status="failed", error=str(error))
    return report


if __name__ == "__main__":
    options = parser(__doc__)
    options.add_argument("--editor", required=True)
    options.add_argument("--reviewer", required=True)
    options.add_argument("--title", default="样稿审阅")
    options.add_argument("--timeout", type=float, default=120, help="Poll for this many seconds")
    result = run(options.parse_args())
    emit(result)
    raise SystemExit({"completed": 0, "timeout": 2}.get(result["status"], 1))
