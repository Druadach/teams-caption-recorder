#!/usr/bin/env python3
"""Create or update a GitHub Release with mandatory bilingual (English + Chinese) notes.

Usage:
    export GITHUB_TOKEN=<classic token with repo scope>   # or pass --token-file
    python3 scripts/make_release.py \
        --tag v0.2.2 \
        --title-en "Title in English" \
        --title-zh "中文标题" \
        --body-en-file notes_en.md \
        --body-zh-file notes_zh.md \
        --asset TeamsCaptionAssistant.exe=TeamsCaptionAssistant.exe

If --asset is omitted, the release notes are updated without touching existing assets.
"""
import argparse
import json
import mimetypes
import os
import sys
import urllib.parse
import urllib.request

REPO = "Druadach/teams-caption-recorder"


def api(token, method, url, payload=None, raw=None, ctype=None):
    headers = {"Authorization": "token " + token, "User-Agent": "tcr-release-script"}
    data = None
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    elif raw is not None:
        data = raw
        headers["Content-Type"] = ctype or "application/octet-stream"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=60) as resp:
        body = resp.read()
        return resp.status, (json.loads(body.decode("utf-8")) if body else {})


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--tag", required=True)
    ap.add_argument("--title-en", required=True)
    ap.add_argument("--title-zh", required=True)
    ap.add_argument("--body-en-file", required=True)
    ap.add_argument("--body-zh-file", required=True)
    ap.add_argument("--asset", action="append", default=[], help="local_path=asset_name")
    ap.add_argument("--token-file", default="")
    args = ap.parse_args()

    token = os.environ.get("GITHUB_TOKEN", "").strip()
    if args.token_file:
        token = open(args.token_file, encoding="utf-8").read().strip()
    if not token:
        sys.exit("GITHUB_TOKEN or --token-file is required")

    body_en = open(args.body_en_file, encoding="utf-8").read().strip()
    body_zh = open(args.body_zh_file, encoding="utf-8").read().strip()
    if not body_en or not body_zh:
        sys.exit("Both English and Chinese release bodies must be non-empty.")

    name = f"{args.tag} — {args.title_en} / {args.title_zh}"
    body = f"## English\n\n{body_en}\n\n---\n\n## 中文说明\n\n{body_zh}\n"
    base = f"https://api.github.com/repos/{REPO}"
    payload = {
        "tag_name": args.tag,
        "target_commitish": "main",
        "name": name,
        "body": body,
        "draft": False,
        "prerelease": False,
    }

    try:
        _, rel = api(token, "GET", f"{base}/releases/tags/{urllib.parse.quote(args.tag)}")
    except Exception:
        _, rel = api(token, "POST", f"{base}/releases", payload=payload)
    else:
        _, rel = api(token, "PATCH", f"{base}/releases/{rel['id']}", payload=payload)

    existing = {a["name"]: a["id"] for a in rel.get("assets", [])}
    for spec in args.asset:
        local_path, asset_name = spec.split("=", 1)
        if asset_name in existing:
            api(token, "DELETE", f"{base}/releases/assets/{existing[asset_name]}")
        data = open(local_path, "rb").read()
        ctype = mimetypes.guess_type(asset_name)[0] or "application/octet-stream"
        api(token, "POST", f"https://uploads.github.com/repos/{REPO}/releases/{rel['id']}/assets?name={urllib.parse.quote(asset_name)}",
            raw=data, ctype=ctype)

    # Read-back verification
    _, check = api(token, "GET", f"{base}/releases/{rel['id']}")
    assert "## English" in check["body"] and "## 中文说明" in check["body"], "missing bilingual sections"
    print("BILINGUAL_RELEASE_OK", check["html_url"], check["name"])


if __name__ == "__main__":
    main()
