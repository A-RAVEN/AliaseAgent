"""Build a role, derive a template and verify the recipient's saved instructions."""

import argparse
from pathlib import Path
from uuid import uuid4

from common import ManagementError, client, emit


def compose(args):
    call = client(args)
    templates = call("template.list")["templates"]
    source = next((t for t in templates if t["name"] == args.source), None)
    if source is None:
        raise ValueError(f"Unknown source template: {args.source}")
    suffix = uuid4().hex[:8]
    scene = call("scene.create", name=f"开发协作示例-{suffix}")["scene"]["id"]
    if call("prompt.search", sceneId=scene, query="验收员")["items"]:
        raise ValueError("Expected an empty new scene")
    card = call("prompt.save", sceneId=scene, kind="role", name="验收员",
                summary="复核交付", body="先读工件，再记录复核结果。",
                capabilities=["read_file"])["item"]
    rule = call("prompt.save", sceneId=scene, kind="fragment", name="结论格式",
                summary="交付规则", body="结论附一条可复核的证据。")["item"]

    def pin(item):
        return {"id": item["id"], "revision": item["revision"]}

    composition = {"sceneId": scene, "role": pin(card), "fragments": [pin(rule)]}
    name = f"验收员-{suffix}"
    call("template.derive", source=args.source, name=name,
         changes={"promptComposition": composition})
    common, private = "在群里交付结论。", "核对本次清单。"
    preview = call("prompt.preview", promptComposition=composition,
                   systemPrompt=source.get("system_prompt", ""), tools=source["tools"],
                   commonNotes=common, privateNotes=private)
    group = call("group.create", title=f"开发验收-{suffix}", commonNotes=common)["group"]
    member = call("group.member.add", groupId=group["id"], name="验收员",
                  templateName=name, privateNotes=private)["member"]
    stored = call("prompt.snapshot", sessionId=group["id"], memberId=member["id"])["snapshot"]
    if stored is None or stored["rendered"] != preview["rendered"]:
        raise ValueError("Saved instructions differ from the preview")
    return {"sceneId": scene, "template": name, "groupId": group["id"],
            "memberId": member["id"], "rendered": stored["rendered"]}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=("daily", "dev", "test"), required=True)
    parser.add_argument("--source", default="general", help="Existing executable template")
    parser.add_argument("--port", type=int)
    parser.add_argument("--cli", type=Path)
    try:
        emit(compose(parser.parse_args()))
    except (ManagementError, OSError, ValueError) as error:
        emit({"error": str(error)})
        raise SystemExit(1)
