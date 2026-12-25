"""固定查万条库。通过真实 IPC 参数反序列化，核对每个查询和第 2 页。"""
import json
from perf_lookup import measure

if __name__ == '__main__':
    rows = measure("perf_tags", 8)
    print(json.dumps(rows, ensure_ascii=False, indent=2))
    assert {r['query']:r['hits'] for r in rows} == {
        "all":10000,"tag":5000,"tag-query":1000,"tag-page2":1000,
    }
