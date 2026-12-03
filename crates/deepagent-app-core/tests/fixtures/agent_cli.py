"""Synthetic CLI protocol peer. It never calls a model or executes tool requests."""
import json
import os
import subprocess
import sys
import time


def send(value):
    print(json.dumps(value), flush=True)


def receive():
    line = sys.stdin.readline()
    if not line:
        raise SystemExit(0)
    return json.loads(line)


def action(prompt):
    sys.stderr.write("fixture diagnostic password=fixture-secret\n")
    sys.stderr.flush()
    if prompt == "oversized":
        print("x" * (1024 * 1024 + 1), flush=True)
        time.sleep(30)
    if prompt == "hang":
        child = subprocess.Popen([sys.executable, "-c", "import time;time.sleep(120)"])
        with open("child.pid", "w", encoding="ascii") as output:
            output.write(str(child.pid))
        time.sleep(120)
    if prompt == "disconnect":
        raise SystemExit(2)


with open("argv.json", "w", encoding="utf-8") as output:
    json.dump(sys.argv[1:], output)

if "app-server" in sys.argv:
    assert receive()["method"] == "initialize"
    send({"id": 1, "result": {"userAgent": "synthetic"}})
    assert receive()["method"] == "initialized"
    start = receive()
    assert start["params"]["ephemeral"] is True
    assert start["params"]["approvalPolicy"] == "on-request"
    send({"id": 2, "result": {"thread": {"id": "fixture-thread"}}})
    turn = receive()
    prompt = turn["params"]["input"][0]["text"]
    send({"id": 3, "result": {"turn": {"id": "fixture-turn"}}})
    action(prompt)
    send({"id": "fixture-permission", "method": "item/commandExecution/requestApproval", "params": {"threadId": "fixture-thread", "turnId": "fixture-turn", "command": "synthetic command; not executed"}})
    assert receive()["result"]["decision"] == "decline"
    send({"method": "item/completed", "params": {"threadId": "fixture-thread", "turnId": "fixture-turn", "item": {"id": "answer", "type": "agentMessage", "text": "fixture result"}}})
    send({"method": "turn/completed", "params": {"threadId": "fixture-thread", "turn": {"id": "fixture-turn", "status": "completed"}}})
else:
    assert receive()["request"]["subtype"] == "initialize"
    send({"type": "control_response", "response": {"subtype": "success", "request_id": "initialize", "response": {}}})
    prompt = receive()["message"]["content"]
    action(prompt)
    send({"type": "control_request", "request_id": "permission", "request": {"subtype": "can_use_tool", "tool_name": "Write", "input": {"file_path": "synthetic.txt"}}})
    assert receive()["response"]["response"]["behavior"] == "deny"
    send({"type": "result", "subtype": "success", "is_error": False, "result": "fixture result", "usage": {"input_tokens": 1, "output_tokens": 2}})

# Real app-server stays alive after a turn. Exercise explicit host cleanup too.
time.sleep(120)
