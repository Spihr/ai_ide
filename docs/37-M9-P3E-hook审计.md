# M9 P3 Epic 实施记录：Hook 审计

> 日期：2026-12-03
> 范围：P3 epic hooks 的可观测性补口

## 1. 已完成

| 项 | 交付 |
|---|---|
| 审计 kind | `agent.hook`（`crates/store/src/model.rs`） |
| 写入时机 | pre hook 拒绝；post hook 启动失败/超时/输出异常 |
| 数据 | `summary`：`Agent hook <phase>（<tool>）：拒绝/执行失败`；`detail`：`run_id / phase / tool / ok / detail` |
| 会话关联 | 有会话时写 `session_id`；`audit.list {session_id}` 能按会话查 |
| 落库 | `RunEvents::hook` 异步写 `store.record_audit`，失败只打 tracing warn，不阻塞运行 |
| 测试 | `hook_denial_is_written_to_audit`：Node pre hook 拒绝 read，轮询 `audit.list` 直到 `agent.hook` 出现，断言 phase/tool/ok/reason |
| UI | 会话审计面板新增「Hook 拦截」标签/筛选；行内展开 `pre · read · 拒绝 · 原因`，`ok=false` 标红（`hookAuditLine` / `isHookDenied`） |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-core --test agent_flow` | **9 passed** |
| `cargo test -p ai-ide-core --lib` | 245 passed |
| `cargo test -p ai-ide-agent --lib` | 169 passed |
| `cargo fmt --check` / `cargo clippy -D warnings` | 通过 / 0 error |
| `pnpm typecheck` / `pnpm lint` / `pnpm test` | 通过 / 通过 / **710 passed** |

## 3. 未做

- **pre allow 不留痕**：只记拒绝/失败，成功放行不写，避免每工具一条噪音。
- **hook `ask`**：仍按拒绝，没有审批通道。
- **hook 超时杀树**：仍只 kill 直接子进程。

## 4. 设计取舍

1. **只记失败/拒绝**：审计要回答「谁挡了什么」，不是「每个工具都跑过」；后者已有 `agent.tool_result`。
2. **异步落库**：hook 在工具调用链上，不能因为审计写库慢而卡住 Agent；失败只告警。
3. **detail 脱敏**：`record_audit` 统一走 `redact_value`，hook 的 reason 也受同一套规则。
