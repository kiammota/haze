# Copyright (C) 2026 OpenAI
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Generate categorized release notes from commits, including direct pushes to main."""

import argparse
import re
import subprocess
from pathlib import Path


CONVENTIONAL = re.compile(r"^(\w+)(?:\(([^)]+)\))?(!)?:\s*(.+)$")
HEADINGS = ("New features", "Improvements", "Fixes", "Audio", "Plugins", "Performance",
            "Breaking changes", "Technical changes")


def git(*args, cwd=None):
    result = subprocess.run(["git", *args], check=True, capture_output=True, encoding="utf-8", errors="replace",
                            timeout=60, cwd=cwd)
    return result.stdout


def resolve_commit(ref, cwd=None):
    return git("rev-parse", "--verify", "--end-of-options", f"{ref}^{{commit}}", cwd=cwd).strip()


def commits(sha, previous="", cwd=None):
    """Read commits since the previous release. Without a baseline, describe the current commit."""
    end = resolve_commit(sha, cwd)
    revision = f"{resolve_commit(previous, cwd)}..{end}" if previous else end
    output = git("log", "--format=%H%x1f%s%x1f%b%x1e", revision, "--", cwd=cwd) if previous else git(
        "log", "-1", "--format=%H%x1f%s%x1f%b%x1e", revision, "--", cwd=cwd)
    entries = []
    for record in output.split("\x1e"):
        fields = record.strip("\r\n").split("\x1f", 2)
        if len(fields) == 3:
            entries.append(tuple(fields))
    return entries


def describe(entry):
    sha, subject, body = entry
    merge = re.match(r"Merge pull request #(\d+)\b", subject)
    if merge and body.strip():
        subject = body.strip().splitlines()[0]
    pr = re.search(r"\(#(\d+)\)\s*$", subject) or merge
    match = CONVENTIONAL.match(subject)
    kind, scope, breaking, title = match.groups() if match else ("", "", "", subject)
    title = re.sub(r"\s*\(#\d+\)\s*$", "", title).strip()
    categories = set()
    if breaking or re.search(r"(?m)^BREAKING[ -]CHANGE:", body):
        categories.add("Breaking changes")
    primary = {"feat": "New features", "fix": "Fixes", "perf": "Performance", "refactor": "Improvements"}
    if kind.lower() in primary:
        categories.add(primary[kind.lower()])
    topics = set(re.findall(r"[a-z0-9]+", (scope or "").lower()))
    if topics & {"audio", "engine", "dsp", "recording", "transport"}:
        categories.add("Audio")
    if topics & {"plugin", "plugins", "vst", "vst2", "vst3", "clap", "hosting"}:
        categories.add("Plugins")
    return sha, title, pr.group(1) if pr else None, categories or {"Technical changes"}


def escape_markdown(text):
    return re.sub(r"([\\`*_{}\[\]<>])", r"\\\1", text)


def render(entries, repo):
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo):
        raise ValueError("Invalid repository")
    changes = [describe(entry) for entry in entries]
    highlights = [title for _, title, _, categories in changes
                  if categories & {"New features", "Improvements", "Fixes", "Performance", "Breaking changes"}]
    lines = ["### User summary", ""]
    if highlights:
        lines.extend(f"- {escape_markdown(title)}" for title in highlights[:5])
        if len(highlights) > 5:
            lines.append(f"- {len(highlights) - 5} more user-facing changes are listed below.")
    else:
        lines.append("No user-facing changes were identified from the commit messages.")
    for heading in HEADINGS:
        lines.extend(["", f"### {heading}", ""])
        items = [(sha, title, pr) for sha, title, pr, categories in changes if heading in categories]
        if not items:
            lines.append("None recorded.")
        for sha, title, pr in items:
            url = f"https://github.com/{repo}/commit/{sha}"
            links = f"[commit]({url})"
            if pr:
                links += f", [PR #{pr}](https://github.com/{repo}/pull/{pr})"
            lines.append(f"- {escape_markdown(title)} ({links})")
    return "\n".join(lines) + "\n"


def manifest_notes(entries):
    """Keep the updater's existing one-line-per-change manifest format."""
    return "## What's Changed\n\n" + "".join(f"* {describe(entry)[1]}\n" for entry in entries)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--previous", default="")
    parser.add_argument("--repo", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--manifest-notes", type=Path, required=True)
    args = parser.parse_args()
    entries = commits(args.sha, args.previous)
    args.output.write_text(render(entries, args.repo), encoding="utf-8")
    args.manifest_notes.write_text(manifest_notes(entries), encoding="utf-8")


if __name__ == "__main__":
    main()
