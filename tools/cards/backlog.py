"""从主题文档查需求，在本机与 CI 核对双向链接，不保存第二份清单。"""
import argparse
from collections import Counter
from dataclasses import dataclass
from pathlib import Path
import re

DOCS = Path(__file__).resolve().parents[2] / "docs"
KEY = r"B[0-9]{3,}"
TASK = r"[A-Z][A-Z0-9]*-[0-9]{2,}"
STATES = ("待评估", "评估中", "已采纳", "本轮计划", "开发中", "待验收", "已合入", "已发布", "暂缓", "不采纳")
PLANNED = {"本轮计划", "开发中", "待验收", "已合入", "已发布"}


@dataclass(frozen=True)
class Entry:
    key: str
    title: str
    status: str
    kind: str
    task: str
    path: Path
    content: str


def parse_entries(path: Path):
    text = path.read_text(encoding="utf-8")
    blocks = re.split(r'(?m)^<a id="([^"]+)"></a>\s*\n', text)
    if len(blocks) == 1 or len(re.findall(r"(?m)^## ", text)) != len(blocks) // 2:
        raise ValueError(f"{path.name} 的编号锚点与条目数不符")
    for anchor, body in zip(blocks[1::2], blocks[2::2]):
        where = f"{path.name}#{anchor}"
        title = re.match(rf"## ({KEY})[ \u3000]+([^\n]+)\n\n([^\n]+)", body)
        if not title or title[1].lower() != anchor or not title[2].strip():
            raise ValueError(f"{where} 检查标题与编号")
        number = int(title[1][1:])
        if not number or title[1] != f"B{number:03d}":
            raise ValueError(f"{where} 编号从 B001 起，不能重复补零")
        fields = [value.strip() for value in title[3].split(" · ", 5)]
        if len(fields) != 6 or not all(fields):
            raise ValueError(f"{where} 缺少状态、类型、优先级、规模、任务或来源")
        state, kind, priority, size, task, _ = fields
        if state not in STATES or kind not in ("改进", "缺陷", "工程"):
            raise ValueError(f"{where} 状态或类型不在约定范围")
        if priority not in ("P0", "P1", "P2", "待定") or size not in ("大", "中", "小", "待定"):
            raise ValueError(f"{where} 优先级或规模无效")
        if not re.fullmatch(TASK, task) and task != "未排期":
            raise ValueError(f"{where} 任务编号无效")
        if state in PLANNED and (task == "未排期" or "待定" in (priority, size)):
            raise ValueError(f"{where} 选入本轮前应确认任务、优先级与规模")
        required = ["场景", "方案", "前置", "验收"]
        if state in {"待验收", "已合入", "已发布"}:
            required.append("交付")
        if state == "已发布":
            required.append("发布")
        for label in required:
            line = re.findall(rf"(?m)^- \*\*{label}\*\*[ \u3000]*(.*)$", body)
            if len(line) != 1 or not line[0].strip():
                raise ValueError(f"{where} 需要一行{label}说明")
        yield Entry(title[1], title[2], state, kind, task, path, body)


def read_pool(docs: Path = DOCS):
    pool = docs / "backlog"
    index = (pool / "README.md").read_text(encoding="utf-8")
    entries = {}
    for path in sorted(pool.glob("*.md")):
        if path.name == "README.md":
            continue
        if f"]({path.name})" not in index:
            raise ValueError(f"需求池入口缺少 {path.name}")
        for entry in parse_entries(path):
            if entry.key in entries:
                raise ValueError(f"{entry.key} 编号重复")
            entries[entry.key] = entry

    # 路线图只能把某一 B 编号挂到同一项任务；已发布条目（或已合入的纯工程项）允许从活跃排期表收折结项。
    expected = {
        row.key: (row.task, f"backlog/{row.path.name}#{row.key.lower()}")
        for row in entries.values() if row.task != "未排期"
    }
    collapsible = {
        row.key for row in entries.values()
        if row.status == "已发布" or (row.status == "已合入" and row.kind == "工程")
    }
    for line in (docs / "ROADMAP.md").read_text(encoding="utf-8").splitlines():
        if task := re.match(rf"^\| ({TASK}) \|", line):
            links = re.findall(rf"\[({KEY})\]\(([^)]+)\)", line)
            # 引入需求池前已合入的历史行，或所含条目均已结项收折的任务行只保留交付证据。
            has_collapsible = any(
                row.task == task[1] and row.key in collapsible for row in entries.values()
            )
            if not links and "已合入" not in line.split("|")[2] and not has_collapsible:
                raise ValueError(f"{task[1]} 缺少关联需求")
            for key, link in links:
                if expected.pop(key, None) != (task[1], link):
                    raise ValueError(f"{key} 在路线图中重复或与需求池的任务、链接不一致")
    unlinked_active = sorted(key for key in expected if key not in collapsible)
    if unlinked_active:
        raise ValueError("路线图未关联 " + "、".join(unlinked_active))
    return sorted(entries.values(), key=lambda row: int(row.key[1:]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("query", nargs="?", default="", help="状态、编号或关键词")
    query = parser.parse_args().query.strip().casefold()
    try:
        entries = read_pool()
    except ValueError as exc:
        parser.error(str(exc))
    counts = Counter(row.status for row in entries)
    print(" · ".join(f"{state} {counts[state]}" for state in STATES if counts[state]))
    print(f"共 {len(entries)} 项，下一可用编号 B{max((int(r.key[1:]) for r in entries), default=0)+1:03d}")
    matches = [row for row in entries if query in row.content.casefold()]
    for row in matches:
        print(f"{row.key}  {row.status}  {row.task}  {row.title}  docs/backlog/{row.path.name}#{row.key.lower()}")
    if not matches:
        print("无匹配。先换同义词查找，再考虑新建。")


if __name__ == "__main__":
    main()
