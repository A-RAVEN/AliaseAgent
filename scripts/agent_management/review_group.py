"""Reuse editor and reviewer templates and report evidence for one group trigger."""

import subprocess
import time

from common import ManagementError, client, emit, history, parser, sample_request


def inspect(call, report, timeout):
    group_id, trigger = report["groupId"], report["triggerSeq"]
    deadline = time.monotonic() + timeout
    report["status"] = "pending"
    while (remaining := deadline - time.monotonic()) > 0:
        try:
            chain = call("group.chain", groupId=group_id, timeout=remaining)
        except subprocess.TimeoutExpired:
            break
        # The snapshot can advance to a member reply. Decisions and steps still
        # reference the originating trigger, while a new user turn has its own.
        linked = {trigger}
        steps = []
        for step in chain["steps"]:
            if step["triggerSeq"] in linked:
                steps.append(step)
                if step["publicSeq"] is not None:
                    linked.add(step["publicSeq"])
        routes = [route for route in chain["routingDecisions"] if route["triggerSeq"] in linked]
        if chain["triggerSeq"] not in linked:
            time.sleep(min(0.25, max(0, deadline - time.monotonic())))
            continue
        report["chain"] = chain
        report["routingDecisions"] = routes
        report["steps"] = steps
        report["failedSteps"] = [step for step in steps if step["status"] == "failed"]
        if chain["status"] in ("completed", "cancelled", "failed"):
            messages, activities = history(call, group_id, after=trigger)
            report["publicMessages"] = [
                row for row in messages if row["visibility"] == "public" and row["seq"] in linked
            ]
            report["toolSummaries"] = [item for item in activities if item["afterSeq"] in linked]
            reviewer = report["reviewerMemberId"]
            routed = any(
                route["ownerMemberId"] == report["ownerMemberId"]
                and reviewer in route["selectedMemberIds"]
                and not route["fallback"]
                for route in routes
            )
            read = any(item["memberId"] == reviewer and item["toolName"] == "read_file"
                       and item["status"] == "done" for item in report["toolSummaries"])
            replied = any(row["author"] == reviewer for row in report["publicMessages"])
            if chain["status"] != "completed" or report["failedSteps"]:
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
        report["accepted"] = call("group.send", groupId=group_id, text=text)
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
