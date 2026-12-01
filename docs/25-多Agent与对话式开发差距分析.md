# 25 · 多 Agent 与对话式开发差距分析

> 调查日期：2026-11-30
> 调查对象：`E:\ai_ide`，`main` @ `7b2bd7c`（工作区干净）
> 调查方式：设计文档 + 内核/外壳源码逐点核对 + 既有测试与验收报告 + 三款同类产品的公开资料
> 结论口径：**事实**均给出代码位置（`path:line`）或文档位置；**推断**单独标注。

---

## 0. 结论（TL;DR）

1. **这个项目已经是一个成熟度很高的「单 Agent AI IDE」**：内核 13 个 crate（含 `core`）、协议侧 **97 个已接线方法**（`crates/protocol/src/methods.rs:541`）、8 个内置工具 + MCP + 插件工具、会话/审计/检查点/权限持久化、终端/Git/LSP/插件宿主全部落地，工程门禁与验收报告在同类开源项目里属于上乘。
2. **它还不是 DeepSeek Harness / Claude Code / WorkBuddy 意义上的「多 Agent + 对话式开发」产品。** 按这三款产品提炼出的 12 条共性能力基线，本项目**只命中 3 条**（MCP、检查点回滚、部分权限审批），其余 9 条缺失（见 §3.3）。
3. 缺口不在「工具多不多」，而在三个原语：**Agent 身份与树**、**按 Agent 裁剪工具/模型/提示**、**子 Agent 结果回传通道**。三者当前一个都没有（见 §4.1）。
4. 「对话开发」在当前实现里被拆成了两条互不相通的线：**有历史的对话不能动手**（`llm.chat_stream` 恒 `tools: []`），**能动手的 Agent 没有历史**（`agent.start` 只装配 `system + @引用 + goal`，且外壳恒传 `session_id: null`）（见 §2.3）。这是「通过对话开发项目」最直接的产品级断点。
5. 好消息：**这是加法，不是重写。** AgentLoop 建造器、权限闸门、AgentHub、检查点记录器、MCP/插件工具注入都能直接复用；主要成本在「裁剪 + 编组 + 回传 + 事件面 + UI」。建议按 §6 的 P0–P5 推进；[26 号方案](./26-M9-多Agent与对话式开发方案.md) 按任务级拆解后，P0+P1 约 38.5 人日可跑通「Lead 带 1–2 个只读子 Agent」的最小团队（本文初估偏乐观，以 26 为准）。

### 能力评分（10 分制，基于本报告证据）

| 维度 | 现状 | 说明 |
|---|---|---|
| 工具与扩展生态（MCP/插件/LSP/Git/终端） | **8.5** | 协议化、可审计、有真实 Server 验收；同类里不弱 |
| 单 Agent 执行闭环 | **7.0** | 循环稳、工具全、审批有、e2e 真实模型 4/4；但无步骤事件、工具串行 |
| 对话式开发闭环 | **3.0** | 对话与执行两条线；无计划、无历史、无交付物、无运行归属 |
| 多 Agent 编排 | **0.5** | 无身份、无父子、无裁剪、无回传 |
| 治理与安全 | **5.0** | 权限表/审计/检查点齐全，但工作区内写盘默认放行、无 OS 沙箱 |
| 技能/规则/自动化 | **1.5** | 插件能带工具与命令，但没有 SKILL.md、没有仓库规则文件、没有 hooks、没有定时任务 |

---

## 1. 调查范围与方法

### 1.1 读过的材料

| 类别 | 材料 |
|---|---|
| 需求与架构 | `docs/01-需求规格说明.md`、`docs/02-系统架构设计.md`、`docs/04-AI能力与Agent设计.md`、`docs/05-里程碑与验证计划.md` |
| Agent 与治理 | `docs/10-M4-验收报告.md`、`docs/11-M5-验收报告.md`、`docs/13-M7-验收报告.md` |
| 插件与 UI | `docs/14-插件系统设计.md`、`docs/24-插件UI贡献点设计.md`、`docs/23-插件-P5-验收报告.md` |
| 代码 | `crates/agent/*`、`crates/core/src/agent_api.rs`、`context.rs`、`checkpoint.rs`、`state.rs`、`crates/protocol/*`、`apps/desktop/src/renderer/src/{ai-store,agent-store,session-bridge,command-registry}.ts` 与对话/Agent 面板 |
| 验证 | `crates/agent/tests/agent_loop.rs`、`crates/core/tests/permission_flow.rs`、`scripts/e2e-m4.mjs`、`git log` |
| 竞品 | DSH 本机安装版内置文档与工具目录、Claude Code 官方文档、WorkBuddy 官方文档（链接见附录 B） |

### 1.2 事实核对方式

- 每个结构性结论都回到源码确认，避免只信 README（已发现文档滞后，见 §2.4）。
- 「支持 / 不支持」按**产品语义**判断，不按「代码里有没有类似字符串」判断。例如权限覆盖字段存在，但它拦不住默认放行的写盘，就不算「按角色限权」。
- 竞品能力以官方文档为准；文档未明示的（如 WorkBuddy 成员间是否直连）标注为「未明示」，不替它补全。

---

## 2. 项目现状：一个成熟的「单 Agent AI IDE」

### 2.1 能力面（已实现）

| 域 | 已落地 | 证据 |
|---|---|---|
| 编辑器/工作区 | 文件树、Monaco 多标签、保存（乐观锁 + CRLF 还原）、文件名/内容/符号检索、外部改动监听、后台索引 | README「已可运行的能力」；`crates/core/tests/workspace_flow.rs` |
| 模型接入 | Provider/模型目录、密钥加密、OpenAI 兼容流式、取消、token 计数、错误分类 | `crates/llm`、`crates/core/src/llm_api.rs` |
| 上下文 | `@文件/@文件夹/@选区` 注入、8000 token 预算、截断/离线摘要分流 | `crates/core/src/context.rs:125-149`、`context.rs:433-466` |
| 单 Agent | 8 内置工具 + MCP 工具 + 插件工具、四动作审批、检查点写钩子、审计 | `crates/agent`、`agent_api.rs:650-713` |
| 持久化 | 会话/消息/审计/权限规则（SQLite）、导出、会话分叉、检查点回滚（逐文件 SHA-256） | `crates/store`、`crates/core/src/session_api.rs`、`checkpoint.rs` |
| 终端/Git | PTY 多会话、Git 18 个方法（含单 hunk 暂存、冲突读写、stash） | `crates/terminal`、`crates/git`、`crates/protocol/src/methods.rs` |
| MCP | stdio + HTTP(SSE)、`mcp__<server>__<tool>` 注入 Agent、复用同一权限闸门 | `crates/mcp`、`crates/core/src/mcp_tools.rs` |
| 插件 | 子进程宿主、能力闸门、fs/net/llm 宿主 API、工具/命令/声明式视图/外部视口 | `docs/14`、`docs/24`、`crates/core/src/plugin_host.rs` |
| LSP | stdio 客户端、五方法 + 诊断事件、Monaco 四 provider | `crates/lsp`、`apps/desktop/src/renderer/src/lsp-providers.ts` |

**协议能力数**：`IMPLEMENTED` 实际为 **97**（`crates/protocol/src/methods.rs:541`）；README 与 `docs/00` 里仍写 89，属文档滞后。

### 2.2 Agent 运行时的精确事实

| 项 | 现状 | 证据 |
|---|---|---|
| 运行入口 | `agent.start` 接收 `session_id? / model_ref / goal / mode / context_refs / max_steps? / permissions_override?` | `crates/protocol/src/dto.rs:1429-1450` |
| 首轮消息 | **硬编码 system prompt + 可选 @引用 system + 单条 user goal**，不读会话历史 | `agent_api.rs:84-92`、`agent_api.rs:562-589` |
| 模式 | `chat` 只调一次模型（无工具）；`agent` 跑完整循环；`inline` 走工具循环 | `agent_api.rs:591-601` |
| 循环上限 | 默认 **24 轮 / 64 步**；协议只暴露 `max_steps`，轮数写死默认值 | `crates/agent/src/runner.rs:48-51`、`agent_api.rs:387-390` |
| 工具调用 | 模型一次返回多个 `tool_calls` 也**逐个串行**执行，无并行、无并发合并 | `runner.rs:340-425` |
| 工具执行 | `Tool::call` 是**同步**签名；`run_command` 内部 `thread::sleep` 轮询，默认阻塞 120s | `registry.rs:89`、`tools/run_command.rs:261-289` |
| 事件面 | Agent 只有两条通知：`agent.approval_required`、`agent.finished`；**没有步骤/工具/文本增量事件** | `methods.rs:359-362`、`agent_api.rs:546-624` |
| 审批 | 四动作，core 侧超时 120s；但判定只对「命令」与「缺路径的写」发问，**工作区内读写默认放行** | `permission.rs:47`、`permission.rs:623-653`、`agent_api.rs:73` |
| 工具白名单 | **无**。注册表只增不减，`specs()` 全量下发 | `registry.rs:129-147` |
| 运行登记 | 按 `run_id` 可并行多条，但无并发上限、无 `session_id → runs` 索引、无父子关系 | `agent_api.rs:103-116`、`agent_api.rs:143-150` |
| 结束落库 | 只落检查点 + 审计；**不写会话消息**（`agent.finished` 仅带 `status/steps/summary`） | `agent_api.rs:717-738`、`dto.rs:1515-1523` |
| 工作区 | 恒取「活动工作区」，`agent.start` 没有 `workspace_id` | `agent_api.rs:311-315`、`state.rs:379-387` |
| 取消 | `agent.stop` 置旗标；`$/cancelRequest` **不覆盖 agent run**；工具执行中不可打断 | `dispatch.rs:230-243`、`runner.rs:307-329` |

### 2.3 关键发现：对话与执行是两条平行线

这是「通过对话开发项目」的核心断点，值得单独说清：

- **对话线**：`ChatPanel` → `sendMessage` → `llm.chat_stream`。历史消息由渲染端拼 `bubbles` 后整段带上（所以对话有上下文），但请求里 **`tools: []` 恒空**（`apps/desktop/src/renderer/src/ai-store.ts:734-745, 776-785`），并且 `llm.tool_call` 事件在 `ai-store` 里被直接丢弃（`ai-store.ts:979-981`）。即：**能聊天，但不能动手，也看不见工具调用**。
- **执行线**：`AgentPanel` → `startRun` → `agent.start`。目标是一个独立的 textarea，**不继承对话历史**，且固定 `session_id: null`（`agent-store.ts:192-201`）。运行结果只留在内存里的 `runs[]`，刷新即失，也不进会话历史（`agent-store.ts:96-108, 118-122`）。
- 两条线共用一个全局 `selectedModel`（`ChatPanel.tsx:170-195`），切换会话不影响它；一条会话里无法表达「这条消息由哪个 Agent/模型产出」。

后果：

1. 用户无法说「接着刚才的讨论，把登录页限流做了」——Agent 看不到刚才的讨论。
2. 用户无法审阅「上一轮 Agent 改了什么」——运行不进会话，没有 diff 记录，刷新后连运行列表都没了。
3. 「对话式开发」退化为「在对话框里写完需求，再复制到 Agent 目标框里点启动」。

### 2.4 文档与实现的偏差（做规划前必须先校正）

| # | 文档说法 | 实现事实 | 影响 |
|---|---|---|---|
| 1 | `docs/04` §3.2：`max_steps` 默认 25、`max_parallel_tools` 3（只读可并行） | `DEFAULT_MAX_STEPS = 64`、`DEFAULT_MAX_ROUNDS = 24`；工具全串行（`runner.rs:48-51, 340-425`） | 按文档做容量/并行规划会失真 |
| 2 | README：Agent「diff 预览与审批」 | 工作区内写盘默认放行，只有命令/缺路径才审批；审批卡展示参数原文，不展示 diff | 安全预期与真实行为不符 |
| 3 | README / `docs/00`：能力清单 89 | 实际 97（`methods.rs:541`） | 对外口径滞后 |
| 4 | `docs/04` 文件头：检查点与 MCP 尚未实现 | 均已落地并有验收报告 | 文档版本停留在 M4 前 |

> 建议把「文档回写」纳入 P0 的完成定义，否则后续每一刀都建立在过时前提上。

---

## 3. 对标：DSH / Claude Code / WorkBuddy

### 3.1 三款产品的多 Agent 机制（官方资料要点）

**DeepSeek Harness（本机 0.2.2-rc.5）**

- `subagent`（spawn，干净上下文）与 `subagent_fork`（继承父会话已完成轮次）两种派发；可带 `agentPreset`、`cwd`、`outputSchema`、`depthLimit`。
- 控制面工具独立：`list_agents`、`send_message`（可给树内任意 Agent）、`interrupt_agent`、`wait_agent`；子 Agent 完成自动回传结果。
- `workflow`：模型编写 JS 脚本，提供 `agent()/pipeline()/parallel()/phase()/log()`，在沙箱 VM 里按文件策略执行，有 `maxTotalAgents` 上限。
- Agent Teams：`team_task_*` 在子 Agent 树里共享任务板/任务 DAG。
- Agent Preset = 模型路由 + 工具集 + 系统提示 + 技能，按会话选择。
- 另有 skills、hooks（含 Claude Code/Codex 适配）、三档沙箱（read-only / workspace-write / full）、goal 自动续跑、定时任务、`present` 交付物。

**Claude Code**

- 子 Agent 定义在 `.claude/agents/*.md`，frontmatter 可写 `tools:`（可细到 `Agent(worker, researcher), Read, Bash`）与模型；独立上下文窗口；内置 Explore 只读子 Agent。
- Agent Teams：一个会话当 lead，负责拆解、派活、汇总；teammate 各自独立上下文、可互发消息。
- 并行 + 后台（`Ctrl+B` 推到后台）、`--worktree` 每会话独占文件副本。
- Plan mode（只读探索 → 方案 → 确认后执行）、`/rewind` 检查点回滚、CLAUDE.md 记忆、Skills、Hooks（PreToolUse/PostToolUse 等）、插件市场、MCP。

**WorkBuddy（腾讯）**

- 专家 = 「人设 + 方法论 + 工具链」的角色；专家团 = 团长自动拆解 → 成员并行 → 团长整合交付；官方明确适合需求分析/方案设计/评审类多角色任务。
- Craft / Plan / Ask 三种模式（直接干 / 先出方案待确认 / 只分析不动文件）。
- Skills（兼容 OpenClaw，市场一键装）、MCP + 连接器、定时任务、记忆。
- 安全中心：沙箱总开关、文件/命令/网络三态规则、工具级管控、自动备份快照、删除保护、审计中心。
- 结果区按任务类型展示产物/全部文件/变更/预览；多窗口多任务并行。

### 3.2 能力矩阵（本项目 vs 三款）

图例：● 原生一等支持；◐ 部分/间接；○ 无或未明示。

| 能力项 | 本项目 | DSH | Claude Code | WorkBuddy |
|---|---|---|---|---|
| 角色化 Agent 定义 | ○ | ● preset | ● `.claude/agents` | ● 专家 |
| 按 Agent 裁剪工具 | ○ | ● | ● `tools:` | ◐ 随 Skill/MCP |
| 子 Agent 上下文隔离 | ○ | ● spawn/fork | ● 独立窗口 | ◐ 未明示 |
| 同会话并行派发 | ○ | ● | ● + 后台 | ● 多任务 |
| 团队编排（lead→成员→汇总） | ○ | ● Agent Teams | ● Agent Teams | ● 专家团 |
| Agent 间直接消息 | ○ | ● `send_message` | ● | ○ 仅向上汇总 |
| 步骤/工具级过程可见 | ◐ 仅审批+结束 | ● | ● | ● |
| 计划模式 / 待办 | ○ | ◐ | ● Plan mode | ● Plan |
| 仓库规则/记忆文件 | ○ | ◐ skills/goal | ● CLAUDE.md | ● 记忆 |
| 技能包（SKILL.md 类） | ○ | ● | ● | ● |
| MCP | ● | ● | ● | ● |
| 插件/市场 | ◐ 本地插件宿主，无市场 | ● | ● marketplace | ◐ 技能市场 |
| 生命周期 hooks | ○ | ● | ● 最丰富 | ○ |
| 沙箱分级 | ○ 仅 PathGuard | ● 三档 | ● 权限模式 | ● 两档 |
| 检查点回滚 | ● | ◐ worktree+备份 | ● `/rewind` | ◐ 自动备份 |
| 非阻塞长任务/定时 | ○ | ● goal+schedule | ◐ 后台 | ● 定时 |
| 交付物（present 卡片） | ○ | ● | ◐ | ● |
| 多工作区并行 | ○ 单活动工作区 | ◐ | ● worktree | ● 多窗口 |
| **对话式开发闭环** | **◐** | **●** | **●** | **●** |

### 3.3 同类基线 12 条 → 本项目命中情况

| # | 基线 | 本项目 |
|---|---|---|
| 1 | 一句话需求即可自主规划多步并产出可验收结果 | ◐ 有循环与工具，但无计划、无验收物 |
| 2 | 角色化 Agent（人设+工具+模型） | ○ |
| 3 | 子 Agent 上下文隔离、结果摘要回传 | ○ |
| 4 | 单会话内并行执行且有并发上限 | ○ |
| 5 | 至少一种团队编排范式 | ○ |
| 6 | 工具白名单/工具级开关 | ○ |
| 7 | 沙箱 + 分级审批 | ◐ 有审批无沙箱，写盘默认放行 |
| 8 | 技能包扩展与分发 | ○ |
| 9 | MCP 作为外部系统统一入口 | ● |
| 10 | 生命周期扩展点（hooks/等价） | ○ |
| 11 | 可回滚（检查点/备份/worktree） | ● |
| 12 | 非阻塞长任务（后台/定时） | ○ |

**命中 3/12：MCP、检查点回滚、部分权限审批。** 其余 9 条为缺口。

> 这不是说项目差，而是说「同类」的定义域不同：本项目当前是 **AI IDE（单 Agent 助手）**，三款对标产品是 **Agent 工作台/编排器**。要跨过去，补的必须是编排层，而不是再加几个工具。

---

## 4. 差距分析

### 4.1 多 Agent 三缺（P0，最硬）

**① 没有 Agent 身份与树。**
`RunCtx`/`RunEntry` 是扁平的：一个 `run_id`、一个 `model_ref`、一个 `workspace`、一个 decider；没有 `agent_id`、`parent_run_id`、`children`、结果回传通道（`agent_api.rs:109-116, 515-540`）。`AgentStartParams` 也没有角色/预设/工具白名单/`workspace_id` 字段（`dto.rs:1429-1450`）。父 Agent 拿到子结果的唯一载体是 `agent.finished.summary`（`dto.rs:1515-1523`）。

**② 没有「按 Agent 裁剪能力」的抽象。**
- 注册表只增不减：`with_tool`/`with_tools` 是唯一入口，`specs()` 全量下发（`registry.rs:129-147`）。
- 系统提示是唯一常量 `SYSTEM_PROMPT`（`agent_api.rs:84-92`），没有 profile/prompt 库。
- 一次运行只有一个 `model_ref`，没有子 Agent 模型覆盖。
- `permissions_override` 只作用于「本来就要问」的 Ask 分支，拦不住策略放行的工具，也不会把工具从 schema 去掉（`agent_api.rs:966-976`、`permission.rs:623-653`）。

> 于是「只读探索者」「评审者」「低配模型跑杂活」这三类最常用的子 Agent **都无法表达**。这比「缺一个 spawn 工具」严重：工具可以硬造，权限与 schema 造不出来。

**③ 没有结果通道与运行控制面。**
协议只有 `agent.start / stop / decide`，没有 `agent.list / get / message`，没有 `agent.started / step / tool_call / tool_result / message` 事件（`methods.rs:84-89, 359-362`）。父 Agent 无法「派了活之后等结果」，UI 也无法「点开某个成员看它在干什么」。

### 4.2 对话式开发闭环断裂（P0）

| 环节 | 现状 | 差距 |
|---|---|---|
| 需求表达 | 对话面板能聊，Agent 面板另开一个目标框 | 不能「就着这段对话开工」 |
| 上下文 | `@` 引用可注入；无仓库规则文件、无自动项目结构摘要 | 每次都要重新挑文件；模型不知道项目约定 |
| 计划 | 无 plan/todo 工具与视图（FR-4.8 仍是 P2，`docs/01:96`） | 无法「先给方案再动手」 |
| 执行 | 工具全、循环稳 | 过程不可见，写盘默认放行 |
| 审阅 | 无 diff 卡片、无逐文件变更视图；检查点有但入口在另一个面板 | 用户只能事后 `git diff` |
| 交付 | 无 `present`/产物登记；运行不进会话 | 「这次交付了什么」不可追溯 |
| 续跑 | 无 goal、无后台、无定时 | 长任务只能一直开着窗口 |

### 4.3 可观测性（P0）

内核 Agent 路径**不向主进程转发任何文本/工具增量**（`agent_api.rs:546-624`）；`llm.tool_call` 在对话侧被丢弃（`ai-store.ts:979-981`）。渲染端 `AgentRun` 只有 7 个字段（`agent-store.ts:96-108`），没有阶段、工具、耗时、token。`e2e-m4` 的脚本注释也明说「内核只回两类事件，看不出模型第几轮调了什么工具」，所以它只能在本地起 HTTP 录制代理反推——**这是测试脚本在替产品补可观测性**（`scripts/e2e-m4.mjs` 头部注释）。

### 4.4 并发与写盘安全（P1）

- 工具同步 + 串行（`registry.rs:89`、`runner.rs:340-425`）。`run_command` 阻塞 worker 最长 120s；并行 Agent 一多会挤死 tokio 调度。
- 跨 run 无文件锁；`fs_ops::write_file` 只有原子写与**可选** `expected_hash` 乐观锁（`crates/workspace/src/fs_ops.rs:68-113`）。两个子 Agent 改同一文件 → 后写覆盖先写。
- 检查点按 run 独立（`checkpoint.rs:486-508`）：回滚任一子 Agent 的快照会盖掉其他 Agent 的成果。
- 工作区是隐式的：`agent.start` 恒取活动工作区（`agent_api.rs:311-315`），关闭工作区也不会停掉在途 run。

### 4.5 权限模型（P1）

- 写盘默认放行（`permission.rs:646`）——对「低信任模型 + 多 Agent」是危险默认值；Claude Code 默认是「编辑需批准或 acceptEdits」，DSH 是「沙箱档位 + 审批预设」分离。
- 没有 OS 级沙箱：只有 `PathGuard`（路径边界）+ 敏感名单，进程仍拥有用户全部权限。
- 没有工具级规则表（按工具/MCP/单工具禁用）与网络域名规则；WorkBuddy 安全中心是这块的成熟参照。
- 审批只有单一事件流、无队列/优先级/剩余时间显示；**Agent 运行**的审批卡只在 AI 侧栏挂载（插件宿主那条另有全局浮层），切到资源管理器就看不见（`App.tsx:229-233`）——长任务时用户很容易错过询问直到 120s 超时判拒。

### 4.6 技能 / 规则 / hooks（P1）

- 无 `SKILL.md` 发现与注入；无 `AGENTS.md`/`CLAUDE.md` 式仓库规则；无面向用户的扩展 hooks（只有内部的检查点 `WriteHook`、panic hook、前端 `SessionBridgeHooks` 回调；git 的 hooks 由系统 git 自己跑）。
- 插件系统其实已经具备承载技能的基础：子进程、`host/llm.chat`、`host/fs.*`、`host/net.fetch`、声明式视图、命令（`docs/14 §7`）。但插件**不能**注册 Agent/对话参与者，也不能给 Agent 注入「技能描述」；工具注入仍是 `plugin__<id>__<tool>` 一视同仁。

### 4.7 长任务 / 自动化（P2）

- 无 goal 对象与自动续跑；循环到 24 轮/64 步即停，停止后没有「继续」语义（只能重开一次运行，且没有历史）。
- 无后台任务队列、无定时任务、无成本预算（只有步数上限）。
- `RunLimits` 不可从协议配轮数，也没有 token/费用上限。

### 4.8 工程与测试（P1）

- **没有任何 `agent.start` 端到端测试**：仓内不存在 `agent_flow.rs`，全仓无测试调用 `agentApi::start`/`drive_run`；`crates/core/tests` 覆盖会话/检查点/权限/MCP/插件，唯独 Agent 主路径只有零件单测（`crates/agent/tests/agent_loop.rs` 证明循环，不证明接线）。
- 前端无组件测试（`*.test.tsx` 为 0），审批卡/运行面板只有人工验收。
- 因此任何多 Agent 改造都会先撞上「改完不知道有没有坏」的问题。P0 必须补一条真实的 agent 端到端用例。

---

## 5. 目标设计（M9 提案）

### 5.1 设计原则

1. **不重写**：AgentLoop / PermissionGate / AgentHub / CheckpointRecorder / MCP/插件注入全部复用；新层只做「裁剪、编组、回传、事件」。
2. **身份先于能力**：先有 `AgentProfile` 与 `run` 树，再谈并行；否则并行出来的是「一群没有名字、权限相同、结果无处可去的 run」。
3. **对话即入口**：一个会话线程承载 Chat/Plan/Agent/Team 四种模式；Agent 消息与工具卡片都进同一个线程。
4. **默认安全**：写盘默认审批（可切 acceptEdits），子 Agent 默认只读；权限在**注册表层**裁剪，不只依赖闸门。
5. **事件驱动 UI**：先定协议事件，再写 UI；不做「UI 猜内核在干什么」。

### 5.2 内核分层

```
crates/agent
├─ profile.rs      AgentProfile { id, name, role, system_prompt, model_override,
│                                 tool_filter, permission_mode, limits, context_policy }
├─ registry.rs     + Registry::filtered(&ToolFilter)（或 Arc<Tool> 视图，避免全量克隆）
├─ runner.rs       + RunEventSink（step/tool_call/tool_result）；+ 只读工具并行
└─ team.rs         （可选）任务板/依赖图的数据结构，纯逻辑

crates/core
├─ agent_api.rs    → AgentRuntime：spawn_run(profile, parent, session, workspace, goal)
│                    RunCtx 增 parent_run_id / agent_id / profile / sink
├─ agent_tools.rs  新工具：spawn_agent / send_message / wait_agent / list_agents / todo_write
├─ agent_store.rs  落库：agent_run / agent_message / task（迁移 0004+）
└─ context.rs      + build_for_run(会话历史 + @引用 + 规则文件 + profile 预算)
```

**AgentProfile 内置预设（首批）**：

| id | 角色 | 工具 | 默认模型 | 用途 |
|---|---|---|---|---|
| `lead` | 主控 | 全量 + 编排工具 | 用户所选 | 拆解、派活、汇总 |
| `explore` | 探索者 | read/list/grep (+ MCP 只读) | 轻量 | 扫仓库、找入口 |
| `plan` | 规划师 | read/list/grep | 中档 | 只读探索并产出方案 |
| `coder` | 实现者 | 读写 + 命令 | 强模型 | 改代码、跑测试 |
| `reviewer` | 评审者 | read/list/grep + git.diff | 强模型 | 只读审查、给结论 |

### 5.3 协议增补（示例，非最终稿）

```text
agent.start        扩展：agent_id/profile_id、session_id 必填（或自动建）、history 策略
agent.spawn        新：{parent_run_id, profile_id, goal, context_refs, workspace_id}
agent.list / get   新：运行树、状态、步数、用量、产物
agent.message      新：父 ↔ 子 / 用户 → 指定 Agent
agent.finished     扩展：artifacts、usage、parent_run_id、agent_id

事件（单向）
agent.started      {run_id, parent_run_id, agent_id, goal}
agent.step         {run_id, index, phase: thinking|tool|done}
agent.tool_call    {run_id, call_id, tool, args(脱敏), risk}
agent.tool_result  {run_id, call_id, ok, summary, duration_ms}
agent.plan         {run_id, tasks:[{id,title,status}]}
agent.message      {from, to, text}
agent.finished     {status, steps, summary, usage, artifacts}
```

表结构（SQLite，新增迁移）：

```sql
agent_run(id, parent_run_id, session_id, workspace_id, agent_id, status,
          goal, summary, steps, prompt_tokens, completion_tokens,
          started_at, finished_at)
agent_message(run_id, seq, role, content, tool_calls_json, tool_call_id, created_at)
task(id, run_id, title, status, owner_agent_id, created_at, updated_at)
```

### 5.4 外壳

- **统一对话线程**：模式切换 `Chat | Plan | Agent | Team`；`@agent` 提及；每条助手消息带 `agent_id/model` 徽标；工具调用内联为卡片（参数/状态/耗时/结果折叠）；diff 卡片支持接受/拒绝。
- **团队看板**：活动栏新增 `Agent 团队` 视图（或底部面板），显示 lead/成员树、状态、当前步骤、审批数；点成员打开运行详情。
- **计划面板**：todo 列表（pending/in_progress/done），与 `agent.plan` 事件同步。
- **审批收件箱**：把审批从「AI 侧栏」提升为全局浮层（复用 `ApprovalOverlay`），显示倒计时与风险；切换视图不消失。
- **运行恢复**：`agent.list` + 前端 `initAgents()`，刷新/重启后恢复运行树（运行中断的标 `interrupted`）。
- **命令**：`/plan`、`/team`、`/agent <name>`、`/stop`；命令面板补「启动/停止/切换 Agent」。

### 5.5 关键取舍（需要拍板）

| # | 问题 | 选项 | 建议 |
|---|---|---|---|
| 1 | 对话与执行合流 | A. 同一线程（Agent 消息进会话）B. 两条线 + 交接按钮 | **A**；否则永远做不出「接着聊」 |
| 2 | 子 Agent 默认上下文 | A. spawn 干净 B. fork 继承 | **A 默认，显式 fork**；与 DSH/Claude 一致 |
| 3 | 并行写盘 | A. worktree 隔离 B. 文件锁串行 C. 冲突检测 | **P1 先 B（写锁 + 串行）**，P2 上 worktree |
| 4 | 写盘默认审批 | A. 默认审批 B. 默认放行 + 只读预设 | **A**；现状 B 是安全债 |
| 5 | 同步 Tool 改异步 | A. 改 `async fn call` B. 专用执行池 + `block_in_place` | **P1 先 B 保进度，P2 改 A** |
| 6 | 技能格式 | A. 兼容 Claude/DSH SKILL.md B. 自研 | **A**（frontmatter + 正文），降低迁移成本 |
| 7 | OS 沙箱 | A. Windows 受限令牌/AppContainer B. 进程级约束先行 | **B 先行**（cwd/env/网络白名单），A 单独立项 |

### 5.6 一次「团队开发」的目标时序（文字）

```text
用户（统一会话）："给登录页加限流，跑通测试，别动其它模块"
  → lead 调 todo_write 建 3 步计划 → 推 agent.plan → UI 计划面板
  → lead 调 spawn_agent(profile=explore, goal="找登录页与现有中间件")
      → 子 run 推 agent.step/tool_call/tool_result（UI 实时可见）
  → lead 调 spawn_agent(profile=coder, goal="实现限流 + 单测")
      → 写盘审批（默认）→ 用户批准 → 检查点
  → lead 调 spawn_agent(profile=reviewer, goal="审 diff + 跑测试")
  → lead 汇总 → agent.finished(artifacts=[diff, 测试输出]) → 会话落库
  → 用户在同一线程追问："把窗口改成 60s"，lead 带着历史继续
```

---

## 6. 路线图（按可验收切片）

| 阶段 | 主题 | 关键交付 | 验收标准（必须可自动化） | 估算 |
|---|---|---|---|---|
| **P0** | 对话合一 + 可观测地基 | `agent.start` 接会话/历史；Agent 消息落库；`agent.step/tool_call/tool_result` 事件；UI 工具卡片；审批全局浮层；`agent_flow.rs` 端到端 | 一条会话内多轮 Agent 运行可续聊；刷新后运行与消息可恢复；UI 能看到每次工具调用；`cargo test -p ai-ide-core --test agent_flow` 通过 | 8–12 人日 |
| **P1** | Agent Profile + 串行子 Agent | `AgentProfile`/工具裁剪/模型覆盖；`spawn_agent`/`wait_agent`/`list_agents`/`send_message`；运行树协议；团队视图（只读） | lead 派 2 个只读子 Agent，结果摘要回传；`explore` 无法写盘（注册表层拒绝）；子 Agent 事件可见；单测覆盖裁剪与父子 | 10–15 人日 |
| **P2** | 并行 + 写安全 + 计划模式 | 只读工具并行/执行池；写锁或 worktree；取消树；todo 工具 + 计划面板；审批收件箱倒计时 | 2 个只读子 Agent 并行；写操作串行且可取消；计划可勾选；取消 lead 能停整棵树 | 10–15 人日 |
| **P3** | 技能 + 规则 + hooks | SKILL.md 发现/注入/斜杠调用；`AGENTS.md` 仓库规则；hooks（pre/post tool）；插件可贡献技能 | 新建技能后对话里 `/skill` 可用；规则文件影响系统提示；hook 能 deny 一次工具调用 | 8–12 人日 |
| **P4** | 长任务与后台 | goal 自动续跑；后台任务队列；定时任务；token/费用预算；worktree 隔离 | 关窗口后任务继续；定时产出周报；预算耗尽前停 | 10–15 人日 |
| **P5** | 交付物与生态 | `present` 产物卡片、变更集视图、插件市场/技能市场 | 一次任务交付 diff + 测试报告 + 文档，可在会话内打开 | 8–12 人日 |

> 估算按 1 名熟悉本仓的工程师计，含测试与文档回写，不含 UI 视觉打磨。P0–P2 是「能不能被称为同类」的分水岭。**本表为初估；任务级拆解后修订为 P0 23 / P1 15.5 / P2 13 人日（合计 51.5），见 [26-M9-多Agent与对话式开发方案.md](./26-M9-多Agent与对话式开发方案.md) §4.6。**

---

## 7. 建议的第一刀（P0，两周内可验收）

**目标**：让「对话 → 执行 → 审阅 → 继续」第一次形成闭环，且过程中每一步可见。

1. **协议**（`crates/protocol`）：`AgentStartParams` 增 `agent_id`/`profile_id`（先只放 `default`）；`agent.finished` 增 `usage`/`artifacts`；新增 `agent.step`、`agent.tool_call`、`agent.tool_result` 三事件与 `agent.list` 方法；同步 `IMPLEMENTED` 与 `methods-contract.test.ts`、`policy.ts`。
2. **上下文**（`agent_api.rs` + `context.rs`）：`agent.start` 按 `session_id` 读历史（近 N 轮 + 摘要），拼在 goal 之前；无 `session_id` 时自动建会话；保留 `@引用` 注入顺序。
3. **落库**（`crates/store` 迁移 + `agent_api.rs`）：运行开始/结束写 `agent_run`，每条助手消息与工具结果写 `agent_message`；`agent.finished` 后由内核直接 `append_message`，不再依赖外壳。
4. **事件**（`agent_api.rs` + `runner.rs`）：给 `AgentLoop` 加 `RunEventSink`，在「模型返回 / 闸门裁决 / 工具开始 / 工具结束」四个点发事件；`ProviderTurn` 不再丢弃 reasoning 与增量（可只保留摘要）。
5. **UI**（`ai-store`/`agent-store`/`ChatPanel`）：Agent 运行并入对话线程（`AgentBubble` + `ToolCallCard`）；删除独立 `AgentPanel` 的目标框或降级为「高级」；审批浮层全局挂载；刷新走 `agent.list` 恢复。
6. **测试**：新增 `crates/core/tests/agent_flow.rs`（脚本化 Provider，不联网）：多轮续聊、工具调用事件齐全、落库可查、审批拒绝回灌、取消后状态正确。
7. **文档**：回写 README/00/04 的 89→97、`max_steps` 25→64、并行工具、diff 审批等偏差。

**P0 完成定义（DoD）**：在同一会话里连续两轮让 Agent 改文件并跑测试；第二轮模型能引用第一轮结论；刷新后两轮消息与工具卡片仍在；全过程无一条「UI 不知道内核在干什么」。

---

## 8. 风险与对策

| 风险 | 表现 | 对策 |
|---|---|---|
| 上下文爆炸 | 子 Agent 各自带历史，主上下文被撑爆 | 子 Agent 默认 spawn 干净；结果只回摘要；主 Agent 的 history 做窗口 + 摘要 |
| 并发写盘互相覆盖 | 两个 coder 改同一文件 | P1 写锁串行；P2 worktree；冲突时保留双方 diff 交用户裁决 |
| 权限绕过 | 子 Agent 借父权限写敏感路径 | 注册表层裁剪 + 每 run 独立 gate + 子 run 继承更严的 permission_mode |
| tokio 被同步工具拖死 | 并行 run 卡住 | 专用执行池（P1）→ async Tool（P2）；`run_command` 降为池内任务 |
| 事件风暴 | 每个 token 都发事件把 IPC 打满 | 文本增量按 50–100ms 批量；工具事件逐条；事件带 run_id 供 UI 分流 |
| 模型不支持多工具 | 小模型不会并行/委派 | 编排工具的描述写清「何时用」；`lead` 预设用强模型；提供无工具降级 |
| 改造面过大 | 一次性改协议+UI+store 失控 | 严格按 P0→P1 切；每刀独立提交 + 独立验收报告（沿用现有节奏） |
| 文档继续漂移 | 规划基于错前提 | 每刀 DoD 含文档回写；CI 加「协议方法数与文档一致」检查 |

**需要用户拍板的 7 个问题**见 §5.5，其中 1/3/4 直接影响 P0–P2 的形态，建议先定。

---

## 附录 A · 证据索引（关键结论 → 代码）

| 结论 | 证据 |
|---|---|
| 97 个已接线方法 | `crates/protocol/src/methods.rs:541` |
| Agent 三方法、两事件 | `crates/protocol/src/methods.rs:84-89, 359-362` |
| `agent.start` 参数 | `crates/protocol/src/dto.rs:1429-1450` |
| 首轮消息不含历史 | `crates/core/src/agent_api.rs:562-589` |
| 系统提示硬编码 | `crates/core/src/agent_api.rs:84-92` |
| 24 轮 / 64 步 | `crates/agent/src/runner.rs:48-51` |
| 工具串行执行 | `crates/agent/src/runner.rs:340-425` |
| 工具同步签名 | `crates/agent/src/registry.rs:89` |
| 注册表只增不减 | `crates/agent/src/registry.rs:129-147` |
| 工作区内写默认放行 | `crates/agent/src/permission.rs:623-653` |
| 审批超时 120s | `crates/core/src/agent_api.rs:73` |
| 运行不落会话 | `crates/core/src/agent_api.rs:717-738`；`dto.rs:1515-1523` |
| 外壳恒传 `session_id: null` | `apps/desktop/src/renderer/src/agent-store.ts:192-201` |
| 对话请求 `tools: []` | `apps/desktop/src/renderer/src/ai-store.ts:776-785` |
| 工具事件被丢弃 | `apps/desktop/src/renderer/src/ai-store.ts:979-981` |
| 运行态只有 7 个字段 | `apps/desktop/src/renderer/src/agent-store.ts:96-108` |
| 审批只在 AI 视图挂载 | `apps/desktop/src/renderer/src/App.tsx:229-233` |
| 无 agent 端到端测试 | `crates/core/tests/` 无 `agent_flow.rs`（16 个测试文件逐个核对） |
| 文档参数偏差 | `docs/04-AI能力与Agent设计.md:139-143` |

## 附录 B · 参考链接

- DeepSeek Harness：<https://github.com/deepseek-ai/deepseek-harness>（本机安装版 0.2.2-rc.5 内置 `docs/subsystems/{subagent,workflow,sandbox,skills}.zh.md`、`docs/tool-catalog.zh.md`）
- Claude Code 子 Agent：<https://code.claude.com/docs/en/sub-agents>
- Claude Code Agent Teams：<https://code.claude.com/docs/en/agent-teams>
- Claude Code Skills：<https://code.claude.com/docs/en/skills>
- Claude Code Hooks：<https://code.claude.com/docs/en/hooks>
- Claude Code Checkpointing：<https://code.claude.com/docs/en/checkpointing>
- Claude Code Plugins/Marketplace：<https://code.claude.com/docs/en/plugins/anthropic-marketplaces>
- WorkBuddy 产品总览：<https://www.workbuddy.cn/llms.txt>
- WorkBuddy 专家 / 专家团：<https://www.workbuddy.ai/docs/workbuddy/From-Beginner-to-Expert-Guide/Function-Description/Expert-Center>
- WorkBuddy 权限与安全沙箱：<https://www.workbuddy.cn/docs/workbuddy/From-Beginner-to-Expert-Guide/Function-Description/Permission-Modes>
- 腾讯 WorkBuddy 专家团介绍：<https://www.tencent.com/zh-cn/your-new-ai-colleague-brought-a-few-friends/>
