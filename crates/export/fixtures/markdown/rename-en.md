# rename.json

> 2026-01-02 03:04 · Alcyo

## Summary

### 结论
- 好

## Ingest

1. 告警

## Flow

```mermaid
flowchart LR
  n1["数据"]
  n2["Ingest"]
  n3["原始表"]
  n4["清洗任务"]
  n5["宽表"]
  n1 --> n2
  n2 --> n3
  n3 --> n4
  n4 --> n5
```

- 宽表: Note: 给 BI 看板用

## Transcript

- **A**: 数据先进采集服务，采集服务写到原始表。
- **B**: 原始表后面有个清洗任务，洗完进宽表。
- **A**: 采集服务这个名字不好，以后统一叫 Ingest。
- **B**: 行，Ingest 那边还要补一个告警。
- **A**: 宽表最后给 BI 看板用。
