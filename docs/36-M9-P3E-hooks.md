# M9 P3 Epic 实施记录：`pre_tool_use` hooks

> 日期：2026-12-03
> 范围：docs/26 的 P3 epic 第三刀（hooks）

## 1. 已完成

| 项 | 交付 |
|---|---|
| 配置 | 工作区 `.aiide/hooks.json` 的 `pre_tool_use[]`：`command` / `args[]` / `timeout_ms`（100ms–60s，缺省 30s） |
| 输入 | 每次工具执行前，把 `{tool, args}` 写成 JSON 到 hook stdin |
| 输出 | hook stdout 回 `{"decision":"allow"|"deny","reason":"..."}`；`ask` 当前按拒绝处理 |
| fail closed | 启动失败、超时、无输出、非 JSON、未知决策、**配置本身坏掉**都按拒绝回灌给模型 |
| 接入点 | runner 在权限闸门之后、写盘留痕与执行之前调用；hook 拒绝不增加步数、不执行工具 |
| 并行 | 配了 hooks 时禁用只读并行，避免绕过 hook |
| 测试 | 配置解析、空配置、Node pre 拒绝、Node post 观察结果 |

### post_tool_use（同一刀）

- `.aiide/hooks.json` 的 `post_tool_use[]` 在工具成功/失败/致命错误后执行
- stdin JSON：`{tool,args,ok,summary,code}`
- stdout 不参与裁决，只要求命令跑通；失败写 `tracing::warn`，不改变已经发生的工具结果
- pre 被拒绝的调用不触发 post（工具没执行）
- 配了任意 hook 时只读并行禁用，保证 pre/post 不被绕过

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-agent --lib` | **170 passed / 0 failed / 6 ignored** |
| `cargo test -p ai-ide-core --lib` | 245 passed |
| `cargo test -p ai-ide-core --test agent_flow` | 8 passed |
| `cargo fmt --check` / `cargo clippy -D warnings` | 通过 / 0 error |

## 3. 未做

- **hook 审计表**：pre 拒绝/post 失败目前只写 `tracing` 日志，未进 `audit` 表。
- **hook `ask` 审批**：当前按拒绝。
- **hook 超时杀进程树**：只 `kill` 直接子进程，未上 Job Object。
- **插件技能**：清单 `skills[]` 尚未接入技能注册表。

## 4. 设计取舍

1. **fail closed**：hook 是用户加的额外闸门，它坏了不能变成放行。
2. **stdin/stdout JSON**：与 docs/26 约定一致，不引入自定义协议。
3. **同步执行**：hook 在工具调用点同步跑，30s 超时；长 hook 会占一个 worker，后续可挪到 block_in_place。
4. **配置坏掉也 fail closed**：文件存在但读不出/不是合法 JSON 时返回 `broken`，所有工具被拒绝；文件不存在才是「没有 hooks」。
