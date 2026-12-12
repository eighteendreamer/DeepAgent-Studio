"""Compare Anthropic Messages thinking parameters without exposing credentials or bodies."""

from __future__ import annotations

import argparse
import json
import os
import time
import urllib.error
import urllib.request


PROMPT = "Reply exactly with DAS_THINKING_PROBE_OK. Keep the response short."
MARKER = "DAS_THINKING_PROBE_OK"


def base_request(model: str) -> dict:
    return {
        "model": model,
        "max_tokens": 4096,
        "stream": True,
        "messages": [{"role": "user", "content": PROMPT}],
    }


def cases(model: str) -> list[tuple[str, dict]]:
    baseline = base_request(model)

    adaptive = base_request(model)
    adaptive["thinking"] = {"type": "adaptive"}

    adaptive_low = base_request(model)
    adaptive_low["thinking"] = {"type": "adaptive"}
    adaptive_low["output_config"] = {"effort": "low"}

    adaptive_high = base_request(model)
    adaptive_high["thinking"] = {"type": "adaptive"}
    adaptive_high["output_config"] = {"effort": "high"}

    effort_only_low = base_request(model)
    effort_only_low["output_config"] = {"effort": "low"}

    effort_only_high = base_request(model)
    effort_only_high["output_config"] = {"effort": "high"}

    effort_only_medium = base_request(model)
    effort_only_medium["output_config"] = {"effort": "medium"}

    effort_only_max = base_request(model)
    effort_only_max["output_config"] = {"effort": "max"}

    enabled_budget = base_request(model)
    enabled_budget["thinking"] = {"type": "enabled", "budget_tokens": 1024}

    disabled = base_request(model)
    disabled["thinking"] = {"type": "disabled"}

    echo_tool = {
        "name": "probe_echo",
        "description": "Return a short diagnostic value when explicitly requested.",
        "input_schema": {
            "type": "object",
            "properties": {"value": {"type": "string"}},
            "required": ["value"],
            "additionalProperties": False,
        },
    }
    one_tool = base_request(model)
    one_tool["output_config"] = {"effort": "high"}
    one_tool["tools"] = [echo_tool]

    one_tool_no_thinking = base_request(model)
    one_tool_no_thinking["tools"] = [echo_tool]

    return [
        ("baseline_no_thinking", baseline),
        ("adaptive_only", adaptive),
        ("adaptive_effort_low", adaptive_low),
        ("adaptive_effort_high", adaptive_high),
        ("effort_only_low", effort_only_low),
        ("effort_only_medium", effort_only_medium),
        ("effort_only_high", effort_only_high),
        ("effort_only_max", effort_only_max),
        ("enabled_budget_1024", enabled_budget),
        ("thinking_disabled", disabled),
        ("one_tool_no_thinking", one_tool_no_thinking),
        ("effort_high_one_tool", one_tool),
    ]


def summarize_error(status: int, body: bytes, api_key: str) -> dict:
    try:
        payload = json.loads(body)
    except (UnicodeDecodeError, json.JSONDecodeError):
        payload = {}
    error = payload.get("error", {}) if isinstance(payload, dict) else {}
    code = error.get("type") or error.get("code") if isinstance(error, dict) else None
    message = error.get("message") if isinstance(error, dict) else None
    if isinstance(message, str):
        message = message.replace(api_key, "[REDACTED]").replace(PROMPT, "[PROMPT]")
        message = message.replace(MARKER, "[MARKER]")[:240]
    return {"status": status, "errorType": code, "errorMessage": message}


def run_case(base_url: str, model: str, api_key: str, name: str, body: dict, timeout: int) -> dict:
    url = base_url.rstrip("/")
    if not url.endswith("/v1"):
        url += "/v1"
    url += "/messages"
    encoded = json.dumps(body, separators=(",", ":")).encode("utf-8")
    request = urllib.request.Request(
        url,
        data=encoded,
        method="POST",
        headers={
            "accept": "application/json",
            "content-type": "application/json",
            "x-api-key": api_key,
            "anthropic-version": "2023-06-01",
        },
    )
    started = time.monotonic()
    try:
        event_types: list[str] = []
        stop_reason = None
        input_tokens = None
        output_tokens = None
        streamed_text = ""
        with urllib.request.urlopen(request, timeout=timeout) as response:
            status = response.status
            for raw_line in response:
                line = raw_line.decode("utf-8", errors="replace").strip()
                if not line.startswith("data: "):
                    continue
                try:
                    event = json.loads(line[6:])
                except json.JSONDecodeError:
                    continue
                event_type = event.get("type")
                if isinstance(event_type, str) and event_type not in event_types:
                    event_types.append(event_type)
                if event_type == "content_block_delta":
                    delta = event.get("delta", {})
                    if delta.get("type") == "text_delta":
                        streamed_text += delta.get("text", "")
                if event_type == "message_start":
                    usage = event.get("message", {}).get("usage", {})
                    input_tokens = usage.get("input_tokens")
                if event_type == "message_delta":
                    stop_reason = event.get("delta", {}).get("stop_reason")
                    usage = event.get("usage", {})
                    output_tokens = usage.get("output_tokens")
        return {
            "case": name,
            "model": model,
            "status": status,
            "result": "ok" if "message_stop" in event_types and stop_reason is not None and MARKER in streamed_text else "incomplete_or_marker_mismatch",
            "markerMatched": MARKER in streamed_text,
            "stopReason": stop_reason,
            "eventTypes": event_types,
            "inputTokens": input_tokens,
            "outputTokens": output_tokens,
            "elapsedMs": round((time.monotonic() - started) * 1000),
            "requestBytes": len(encoded),
        }
    except urllib.error.HTTPError as error:
        body_bytes = error.read(8192)
        return {
            "case": name,
            "model": model,
            "result": "http_error",
            **summarize_error(error.code, body_bytes, api_key),
            "elapsedMs": round((time.monotonic() - started) * 1000),
            "requestBytes": len(encoded),
        }
    except Exception as error:  # noqa: BLE001 - summarize without request/credential details.
        return {
            "case": name,
            "model": model,
            "result": "transport_error",
            "errorType": type(error).__name__,
            "elapsedMs": round((time.monotonic() - started) * 1000),
            "requestBytes": len(encoded),
        }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-url", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--timeout-seconds", type=int, default=30)
    parser.add_argument("--case", action="append", dest="selected_cases")
    args = parser.parse_args()
    api_key = os.environ.get("DEEPAGENT_MESSAGES_PROBE_KEY", "")
    if not api_key.strip():
        raise SystemExit("probe key was not supplied by the local credential bridge")

    results = []
    for name, body in cases(args.model):
        if args.selected_cases and name not in args.selected_cases:
            continue
        result = run_case(args.base_url, args.model, api_key, name, body, args.timeout_seconds)
        results.append(result)
        print(json.dumps(result, ensure_ascii=False), flush=True)
        time.sleep(1)
    passed = sum(result.get("result") == "ok" for result in results)
    print(json.dumps({"total": len(results), "passed": passed, "failed": len(results) - passed}))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
