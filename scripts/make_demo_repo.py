#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
# Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

import argparse
import os
import random
import shutil
import stat
import subprocess
import sys
from pathlib import Path

START_TIME = 1_577_836_800  # 2020-01-01T00:00:00Z
TIME_STEP = 180
DEFAULT_SEED = 20_260_101


def allocate(rng: random.Random, total: int, buckets: int) -> list[int]:
    if buckets == 0:
        return []
    weights = [rng.randint(1, 5) for _ in range(buckets)]
    weight_sum = sum(weights)
    out: list[int] = []
    assigned = 0
    for index, weight in enumerate(weights):
        if index + 1 == buckets:
            share = total - assigned
        else:
            share = min(total - assigned, total * weight // weight_sum)
        out.append(share)
        assigned += share
    return out


def build_stream(commits: int, branches: int, seed: int) -> tuple[bytes, int, int, int]:
    if commits < 1:
        raise ValueError("commits must be at least 1")
    branch_count = max(1, min(branches, commits))
    side_count = min(branch_count - 1, (commits - 1) // 2)
    extra = commits - 1 - 2 * side_count
    rng = random.Random(seed)
    if side_count == 0:
        side_extra, main_extra = 0, extra
    else:
        side_extra = extra * rng.randint(30, 60) // 100
        main_extra = extra - side_extra
    side_lengths = [1 + extra for extra in allocate(rng, side_extra, side_count)]
    main_slots = 2 * side_count + 1
    main_alloc = allocate(rng, main_extra, main_slots)

    stream = bytearray()
    mark = 0

    def emit(text: str) -> None:
        stream.extend(text.encode("utf-8"))

    def emit_commit(ref: str, parents: list[int], branch_index: int, subject: str) -> int:
        nonlocal mark
        mark += 1
        timestamp = START_TIME + (mark - 1) * TIME_STEP
        author = f"Author {branch_index + 1:02d}"
        email = f"author{branch_index + 1:02d}@example.com"
        emit(f"commit {ref}\n")
        emit(f"mark :{mark}\n")
        emit(f"author {author} <{email}> {timestamp} +0000\n")
        emit(f"committer Albero Demo <demo@example.com> {timestamp} +0000\n")
        message = f"{subject}\n".encode("utf-8")
        emit(f"data {len(message)}\n")
        stream.extend(message)
        if parents:
            emit(f"from :{parents[0]}\n")
            for parent in parents[1:]:
                emit(f"merge :{parent}\n")
        content = f"commit {mark} on {ref}\n".encode("utf-8")
        emit("M 100644 inline notes.txt\n")
        emit(f"data {len(content)}\n")
        stream.extend(content)
        return mark

    main_ref = "refs/heads/main"
    main_head = emit_commit(main_ref, [], 0, "initial commit")
    main_marks = [main_head]
    for side in range(side_count):
        for _ in range(main_alloc[2 * side]):
            main_head = emit_commit(main_ref, [main_head], 0, f"main commit {mark + 1}")
            main_marks.append(main_head)
        branch_ref = f"refs/heads/feature/{side + 1:02d}"
        side_head = main_head
        for step in range(side_lengths[side]):
            side_head = emit_commit(
                branch_ref, [side_head], side + 1, f"feature {side + 1:02d} commit {step + 1}"
            )
        for _ in range(main_alloc[2 * side + 1]):
            main_head = emit_commit(main_ref, [main_head], 0, f"main commit {mark + 1}")
            main_marks.append(main_head)
        main_head = emit_commit(
            main_ref,
            [main_head, side_head],
            0,
            f"merge feature/{side + 1:02d}",
        )
        main_marks.append(main_head)
    for _ in range(main_alloc[-1]):
        main_head = emit_commit(main_ref, [main_head], 0, f"main commit {mark + 1}")
        main_marks.append(main_head)

    tag_count = min(6, len(main_marks))
    for tag_index in range(tag_count):
        mark_index = (len(main_marks) - 1) * (tag_index + 1) // tag_count
        target = main_marks[mark_index]
        tag_name = f"v0.{tag_index + 1}"
        timestamp = START_TIME + commits * TIME_STEP + tag_index
        emit(f"tag {tag_name}\n")
        emit(f"from :{target}\n")
        emit(f"tagger Albero Demo <demo@example.com> {timestamp} +0000\n")
        message = f"Release {tag_name}\n".encode("utf-8")
        emit(f"data {len(message)}\n")
        stream.extend(message)

    return bytes(stream), mark, side_count + 1, tag_count


def remove_readonly(func, path, _exc_info) -> None:
    os.chmod(path, stat.S_IWRITE)
    func(path)


def main() -> int:
    parser = argparse.ArgumentParser(description="Create a deterministic demo Git repository.")
    parser.add_argument("path", type=Path)
    parser.add_argument("--commits", type=int, default=20_000)
    parser.add_argument("--branches", type=int, default=24)
    parser.add_argument("--seed", type=int, default=DEFAULT_SEED)
    parser.add_argument("--force", action="store_true")
    args = parser.parse_args()

    repo = args.path.resolve()
    if repo.exists():
        if not args.force:
            print(f"error: {repo} already exists (use --force to replace)", file=sys.stderr)
            return 1
        shutil.rmtree(repo, onexc=remove_readonly)
    repo.mkdir(parents=True)
    try:
        stream, commits, branches, tags = build_stream(args.commits, args.branches, args.seed)
        subprocess.run(["git", "init", "-q", str(repo)], check=True)
        subprocess.run(
            ["git", "-C", str(repo), "fast-import", "--quiet", "--date-format=raw"],
            input=stream,
            check=True,
        )
        subprocess.run(
            ["git", "-C", str(repo), "symbolic-ref", "HEAD", "refs/heads/main"],
            check=True,
        )
        subprocess.run(["git", "-C", str(repo), "reset", "--hard", "--quiet"], check=True)
    except (OSError, subprocess.CalledProcessError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    print(f"created {repo}: {commits} commits, {branches} branches, {tags} tags")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
