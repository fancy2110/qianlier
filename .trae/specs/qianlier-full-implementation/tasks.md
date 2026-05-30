# Tasks

## Phase 1：基础设施与安全基线（第一优先）

- [ ] **Task F1**: Persistence Policy — 持久化策略与实现
- [ ] **Task F2**: Broadcast Lag Diagnostics — 广播滞后诊断
- [ ] **Task F3**: Automated Regression Guards — 自动化回归测试
- [ ] **Task D1**: Sensitive Data Redaction — 敏感数据脱敏

## Phase 2：Service 可靠性（第二优先）

- [ ] **Task A1**: Service Start Result Propagation — 启动结果传播
- [ ] **Task A2**: PCAP Stop Semantics — PCAP 停止语义修复
- [ ] **Task A3**: Settings to Runtime Sync — 设置到运行时同步

## Phase 3：数据架构核心（第三优先）

- [ ] **Task B1**: Move Ingestion Out of TrafficPanel — 摄入解耦
- [ ] **Task B2**: Normalize Selection Ownership — 选择权归一
- [ ] **Task B3**: Filter Model Consolidation — 过滤模型合并
- [ ] **Task B4**: Tree Identity Fix — Tree 节点标识修复

## Phase 4：功能补全与体验（第四优先）

- [ ] **Task C1**: PCAP Record Parsing — PCAP 数据包解析
- [ ] **Task C2**: Non-Proxy Detail Tabs — 非代理记录详情
- [ ] **Task D2**: User Feedback for Actions — 用户操作反馈
- [ ] **Task E1**: Final Visual Polish — 最终视觉打磨

---

# Task Dependencies

```
Phase 1 (parallel):
  F1 ────┐
  F2 ────┤ (no deps, can run in parallel)
  F3 ────┤
  D1 ────┘

Phase 2 (parallel):
  A1 ────┐
  A2 ────┤ (depends on none, but benefit from F2 broadcast foundation)
  A3 ────┘

Phase 3 (sequential within):
  B1 ──► B2 ──► B3 ──► B4
  (B2 depends on B1 [ingestion path changed],
   B3 depends on B2 [filter uses selection],
   B4 depends on B1 [needs UUID from store])

Phase 4 (parallel):
  C1 ────┐
  C2 ────┤ (C2 depends on C1 [needs parsed records])
  D2 ────┤ (depends on D1 [redaction helpers])
  E1 ────┘

Phase 2 can start after Phase 1.
Phase 3 can start after Phase 2 A1 + Phase 1.
Phase 4 can start after Phase 3 B1 + Phase 1 D1.
```
