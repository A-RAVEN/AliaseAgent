"""Create a reviewer and verify two fresh sessions against a workspace sample."""

from common import ManagementError, client, emit, history, parser, sample_request


PROMPT = '你是审稿员。\n职责一：使用 "read_file" 读取用户指定的样稿。\n职责二：引用原文并给出三条修改意见。'
UPDATED_PROMPT = PROMPT.replace("三条修改意见", '一条修改意见，使用 "审稿结论" 作标题')


def run(args):
    call = client(args)
    report = {"status": "failed", "templateName": args.name, "trials": []}

    def read_template(prompt):
        catalog = call("template.list")
        stored = next((item for item in catalog["templates"] if item["name"] == args.name), None)
        if stored is None or stored["system_prompt"] != prompt or stored["tools"] != ["read_file"]:
            raise ValueError("Saved reviewer differs from the requested prompt or tools")
        return stored

    def trial(prompt):
        session = call(
            "session.create", title=f"{args.name}试跑", agentType=args.name,
            workspace=str(args.workspace.resolve()),
        )["session"]
        record = {"sessionId": session["id"], "template": read_template(prompt)}
        report["trials"].append(record)
        record["turn"] = call("agent.send", sessionId=session["id"], text=text)
        record["messages"], _ = history(call, session["id"])
        if record["turn"]["status"] != "completed":
            raise ValueError(record["turn"].get("error") or record["turn"]["status"])
        if not any(
            tool["toolName"].rsplit("/", 1)[-1] == "read_file" and tool.get("status") == "done"
            for message in record["messages"] for tool in (message.get("toolCalls") or [])
        ):
            raise ValueError("The persisted turn contains no successful read_file call")
        if not record["turn"]["finalText"]:
            raise ValueError("The reviewer produced no conclusion")

    try:
        text = sample_request(args)
        catalog = call("template.list", includeLocalCodex=True)
        report["available"] = {key: catalog.get(key) for key in
                               ("executionTargets", "tools", "defaultTools")}
        target = next((item for item in catalog["executionTargets"]
                       if item["provider"] == args.provider), None)
        if target is None:
            raise ValueError("Requested provider is unavailable")
        if target["modelRequired"] and not args.model:
            raise ValueError("--model is required for this execution target")
        if "read_file" not in catalog["tools"]:
            raise ValueError("The core does not expose read_file")
        call("template.save", name=args.name, provider=args.provider, model=args.model,
             tools=["read_file"], systemPrompt=PROMPT)
        trial(PROMPT)
        call("template.patch", name=args.name, changes={"systemPrompt": UPDATED_PROMPT})
        trial(UPDATED_PROMPT)
        report["status"] = "completed"
    except (ManagementError, OSError, ValueError) as error:
        report["error"] = str(error)
    return report


if __name__ == "__main__":
    options = parser(__doc__)
    options.add_argument("--name", default="审稿员")
    options.add_argument("--provider", required=True)
    options.add_argument("--model", default="")
    result = run(options.parse_args())
    emit(result)
    raise SystemExit(0 if result["status"] == "completed" else 1)
