# M9 P3 Epic 实施记录：`/skill` 入口

> 日期：2026-12-03
> 范围：P3 epic「`/skill` 命令入口与 UI 选择器」

## 1. 已完成

| 项 | 交付 |
|---|---|
| 协议 | 新增 `skill.list`（第 101 个已接线方法），返回 `SkillInfo{id,name,description}` |
| 数据源 | 与 `agent.start` 的 `<skills>` 目录同源：工作区 `.aiide/skills` + 插件 `skills[]`；工作区优先 |
| 首轮注入 | `agent.start.skill_id`：core 在首轮 system 消息里插入 `<skill id="...">正文</skill>`，省一次 `use_skill` 往返 |
| UI | Agent 面板新增技能下拉；挂载时拉 `skill.list`，启动时把选中的 id 作为 `skill_id` 传下去 |
| 前端 API | `agentApi.listSkills()`；`StartRunInput.skillId` |
| 测试 | `skill.list` + `skill_id` 首轮正文端到端；前端 `skill_id` 透传 |

## 2. 验证

| 项 | 结果 |
|---|---|
| `cargo test -p ai-ide-protocol --lib` | **380 passed** |
| `cargo test -p ai-ide-core --test agent_flow` | **10 passed** |
| `cargo test -p ai-ide-core --lib` | 245 passed |
| `cargo test -p ai-ide-agent --lib` | 171 passed |
| `cargo test -p ai-ide-plugin --lib` | 68 passed |
| `pnpm typecheck` / `pnpm lint` / `pnpm test` | 通过 / 通过 / **711 passed** |
| `pnpm build` | 通过 |
| `cargo fmt --check` / `clippy -D warnings` | 通过 / 0 error |

## 3. 未做

- 输入框里直接敲 `/skill <id>` 的 slash 解析：当前是下拉选择，不走文本命令。
- 技能选择不随会话记忆：每次启动默认「不使用技能」。
- 插件技能热更新/冲突的 UI 提示。
- 技能正文的预览/编辑入口。

## 4. 设计取舍

1. **选择器而非文本命令**：下拉能直接展示 `skill.list` 的 name/description，用户不用记 id；slash 解析留到命令面板统一做。
2. **首轮 system 注入**：比让模型先调 `use_skill` 少一轮，且技能正文与「用户本次目标」同轮到达。
3. **id 原样透传**：工作区 id 与 `plugin__<plugin>__<skill>` 都由内核解析，外壳不猜前缀。
4. **空目录不报错**：没有活动工作区时 `skill.list` 返回空表，UI 显示「不使用技能」。
