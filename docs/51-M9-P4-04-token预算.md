# M9 P4-04 实施记录：Token 用量与预算

> 日期：2026-12-06
> 范围：P4-04 第二刀（usage 接线 + 目标 token 预算）

## 1. 已完成

| 项 | 交付 |
|---|---|
| usage 接线 | `TurnReply.usage` → `AgentLoop` 累计 → `RunOutcome.usage`；`StreamEvent::Usage` 与 provider 最终返回值都接 |
| 运行落库 | `drive_run` 把 `{input_tokens, output_tokens, total_tokens}` 写入 `agent_run.usage` |
| 目标预算 | 迁移 0009：`token_budget` + `tokens_used`；`advance_goal` 累计本轮 token，超预算自动 completed |
| 续跑 | 自动续跑与恢复都检查 token 预算；已用尽不再起下一轮 |
| 协议 | `goal.create` / `goal.update` 支持 `token_budget`；`GoalView` 回 `token_budget` / `tokens_used` |
| UI | 目标面板可输入 token 预算；列表显示 `tokens_used / token_budget`（0 显示 ∞） |
| 测试 | `goal_token_budget_stops_continuation`：mock 每轮 30 token，预算 15，第一轮后 completed |
| 运行卡片 | `agent-usage` 解析 `usage` JSON，运行头部显示 `total tokens（in / out）`；0/缺失不显示 |
| 前置检查 | `agent.start.goal_id` 在启动前检查轮次/步数/token 预算；已用尽返回 `-32602`，不等跑完再 completed |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-protocol --lib` | 386 passed |
| `cargo test -p ai-ide-agent --lib` | 171 passed / 6 ignored |
| `cargo test -p ai-ide-core --lib` | 246 passed |
| `cargo test -p ai-ide-core --test agent_flow` | **14 passed** |
| `pnpm typecheck` / `pnpm lint` / `pnpm test` / `pnpm build` | 通过 / 通过 / 725 passed / 通过 |
| `cargo fmt --check` / `clippy -D warnings` | 通过 / 0 error |

## 3. 边界

- **后验预算**：先跑完一轮再累计；可能超预算一个 run 的量。
- **不含费用**：没有模型单价表，只累计 token；费用预算需要 provider 价格配置。
- **usage 缺失按 0**：上游没报 usage 时不计入预算，只受轮次/步数约束。
- 手动 `/continue` 与普通 `agent.start` 都受前置预算检查；但目标被重新改为 `active` 后仍可能绕过「completed 后不再跑」的语义（预算检查会拦，轮次检查也会拦）。
- 预算是后验的：一轮跑完才累计；只有「已用尽」在启动前拦截，单轮仍可能超预算一个 run 的量。
- `agent_run.usage` 已有数据，运行卡片头部已展示 token；未展示缓存 token 与费用。

## 4. 下一刀

- 运行卡片展示 token。
- 预算前置检查（启动前按剩余预算拒绝）。
- 费用单价表与费用预算。
- 预算告警（80%）而不是直接 completed。
