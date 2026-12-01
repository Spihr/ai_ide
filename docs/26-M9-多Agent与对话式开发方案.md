# 26 · M9 多 Agent 与对话式开发方案

> 关联：[25-多Agent与对话式开发差距分析.md](./25-多Agent与对话式开发差距分析.md)（现状与差距）、[03-内核接口协议规范.md](./03-内核接口协议规范.md)、[04-AI能力与Agent设计.md](./04-AI能力与Agent设计.md)
> 基线：`main` @ `7b2bd7c`，协议 1.0，97 个已接线方法
> 文档状态：v1.0 待评审 · 本文是施工图，不是验收报告
> 适用版本：`0.2.0` 系列（M9）

---

## 0. 一页纸

### 0.1 目标

把 AI IDE 从「单 Agent 助手」升级为「可编排的 Agent 工作台」，用一句话概括产品形态：

> **一个会话线程里说清要做什么；模型先计划、再派活；一个 Lead 带若干角色化 Agent 并行干活；每一步可见、可审、可停、可回滚；关掉窗口任务还能继续。**

对应四个用户可见变化：

1. **对话即入口**：Chat / Plan / Agent / Team 四种模式共用一条时间线，Agent 的工具调用以卡片内联在对话里。
2. **角色化 Agent**：`lead / explore / plan / coder / reviewer` 各有工具白名单、系统提示与可选模型；只读 Agent 在 schema 层就拿不到写工具。
3. **团队编排**：Lead 通过 `spawn_agent / wait_agent / send_message / list_agents` 派活、收结果；并行有上限，取消能停整棵树。
4. **可治理**：写盘默认审批（可切「自动接受编辑」）、逐文件写锁、运行树落库、刷新/重启可恢复、检查点归属到 run。

### 0.2 五个验收场景（M9 的 Definition of Done）

| 编号 | 场景 | 通过标准 |
|---|---|---|
| **S1** | 续聊改代码 | 同一会话里先让 Agent 给 `src/fetch.ts` 的三个 `fetch` 加 5s 超时，再追问「把超时改成 8s，只改一处」；第二轮请求里能看到第一轮的工具调用与结论；刷新后两轮消息与工具卡片仍在 |
| **S2** | 只读探索 | `explore` 子 Agent 扫描仓库找入口，返回「文件 + 行号 + 摘要」；它请求 `write` 时被注册表拒绝（不是靠提示词）；主 Agent 上下文里只有摘要，没有子 Agent 全过程 |
| **S3** | 并行团队 | Lead 同时派 2 个 `explore`（一个找路由、一个找测试），两者并行执行；UI 团队树同时显示两条运行；任一失败不影响另一条 |
| **S4** | 计划先行 | `Plan` 模式只读探索并产出 3–5 步计划；用户确认后才切执行；计划状态随执行推进 |
| **S5** | 中断与恢复 | 运行中关闭外壳再打开，`agent.list` 恢复运行树（在途标 `interrupted`）；对已完成的写操作可按检查点回滚，且回滚只覆盖该 run 登记过的文件 |

### 0.3 范围与非目标

**范围内**：P0–P5（见 §6）。详细到 P0–P2；P3–P5 只到 epic 级，进入前另出切片方案。

**不做**：云同步 / 账号体系；通用办公交付物（PPT/Excel）；插件市场后端；模型训练 / 微调；macOS / Linux 适配（沿用 Windows 优先）；移动端。

### 0.4 关键数字

| 指标 | 现状 | M9 结束后 |
|---|---|---|
| 协议方法 | 97 | P0 98 → P1 100 → P3 起另计 |
| Agent 事件 | 2 | P0 6（+started/step/tool_call/tool_result）→ P1 7（+message）→ P2 8（+plan；delta 可选不计） |
| 内置工具 | 8 | P0 8 → P1 12（+spawn/wait/list/send）→ P2 13（+todo） |
| Agent 端到端测试 | 0 | P0 ≥6 个场景 → P2 ≥10 |
| 可并行 run | 理论无限、无治理 | 默认总并发 8、单 Lead 子 4、深度 2 |
| 写盘默认 | 工作区内自动放行 | 默认审批，可切自动接受（按工作区记忆） |
| 工作量 | — | P0 ≈23 人日 / P1 ≈15.5 / P2 ≈13；P0–P2 双人约 7 周 |

> 与 [25](./25-多Agent与对话式开发差距分析.md) §6 的估算差异：25 的 8–12 人日是「内核 + 最小 UI」的下限；本方案把**测试脚手架、时间线重构、文档回写、e2e 迁移**都算进完成定义。

---

## 1. 现状约束（来自 25 的调查）

| # | 约束 | 对方案的含义 |
|---|---|---|
| 1 | `RunCtx` 扁平，无父子 / 无 profile（`agent_api.rs:515-540`） | 先补运行树与 profile，再谈 spawn；否则并行的是「无名 run」 |
| 2 | 注册表只增不减，`specs()` 全量下发（`registry.rs:129-147`） | 工具裁剪做在**注册表层**，不能只做闸门 |
| 3 | 事件只有审批与结束（`methods.rs:359-362`） | 先定事件，再写 UI；否则 UI 只能猜 |
| 4 | 对话与执行两条线，Agent 不读历史（`agent_api.rs:562-589`、`agent-store.ts:192-201`） | 合并为一条时间线，内核负责 Agent 消息落库 |
| 5 | 工作区内写盘默认放行（`permission.rs:623-653`） | 改默认值会动 e2e 与用户习惯，必须单独立 ADR |
| 6 | `Tool::call` 同步、串行（`registry.rs:89`、`runner.rs:340-425`） | 并行前先解决 worker 阻塞，否则并行度一高就卡死 |
| 7 | 跨 run 无写锁、检查点按 run 独立 | 并行写盘必须配锁；回滚语义要按 run 归属 |
| 8 | 无 `agent.start` 端到端测试 | P0 第一优先级补 `agent_flow.rs` + mock provider |
| 9 | 文档与实现 4 处偏差（89/97、25/64 等） | 每阶段 DoD 含文档回写 |
| 10 | 多工作区可开，但 Agent 恒取活动工作区（`agent_api.rs:311-315`、`state.rs:379-387`） | `agent.start` 补 `workspace_id`，子 run 显式继承 |

---

## 2. 设计决策（ADR）

> 状态：A = 已定（方案内默认）；P = 待用户拍板。拍板项集中在 §9。

### ADR-01 统一会话线程（A）

**决策**：Chat / Plan / Agent / Team 共用同一条时间线与同一个 `session_id`；Agent 消息与工具结果进会话库，UI 以「时间线 + 工具卡片」渲染。

**替代**：保留两条线，加「交给 Agent」按钮。

**后果**：会话 `message` 表承担工具调用记录；需要 timeline 模型重构（P0-08）。不这么做，永远做不出「接着聊」。

### ADR-02 内核拥有 Agent 消息落库（A）

**决策**：`agent.start` 由内核追加用户消息、助手消息、工具结果；外壳不再为 Agent 运行单独落库。Chat 路径暂维持现状（外壳落库），P3 再统一。

**替代**：外壳继续落库，内核只发事件。

**后果**：`agent.start` 需要 `session_id` 或自动建会话；返回值增加 `session_id / user_message_id`；内核必须能接受 `Store` 不可用的降级路径（不落库但仍可跑，返回 null 并告警）。

### ADR-03 子 Agent 默认干净上下文（A）

**决策**：`spawn_agent` 默认只给「角色提示 + 任务目标 + 显式引用」；`fork` 作为显式选项在 P2 提供，继承父会话已完成轮次。

**理由**：与 DSH / Claude Code 一致；避免上下文污染与 token 爆炸。

### ADR-04 写盘默认审批（A，2026-12-01 开工拍板）

**决策**：`write / edit / apply_diff / create` 默认 `Ask`；用户在审批卡可选「始终允许」（按目录，沿用现有 `scope_of`）。P0 先把默认值落到闸门；工作区级「自动接受编辑」开关在 P1 接 UI，值存 `setting` 表（键 `agent.write_approval:<workspace_path>`，值 `ask|auto`）。

**替代**：维持现状（工作区内自动放行），只在事后展示 diff。

**后果**：`scripts/e2e-m4.mjs` 已对任何 `agent.approval_required` 自动回 `allow_once`，所以不会卡住；但它的「审批次数」断言需要按新默认校正（任务 2 会从 0 变成若干次）。**这是本方案唯一需要产品明确拍板的安全默认值。**

### ADR-05 工具裁剪在注册表层（A）

**决策**：新增 `ToolFilter { allow: Option<Vec<String>>, deny: Vec<String> }`，`ToolRegistry::filtered()` 在构建注册表时裁剪；权限闸门作为第二道防线（`deny_tools` 覆盖 + 路径护栏）。

**理由**：模型看不到工具就不会调用；只靠闸门会出现「反复被拒 → 模型换写法试探」。

### ADR-06 同步工具先 `block_in_place`，P2 上执行池（A）

**决策**：P0/P1 在 `AgentLoop` 调用 `self.registry.dispatch(...)` 的位置（`runner.rs:406`）外包 `tokio::task::block_in_place`（**仅当 runtime flavor 为 multi-thread 时**；`current_thread` 下直接调用，否则 `block_in_place` 会 panic，既有 `#[tokio::test]` 用例会全红）。P2 先压测 4 并发：确认需要池化时，先做 `Arc<dyn Tool>` + `ToolContext` 拥有化，再上 `spawn_blocking` 信号量；否则只做「总并发限流 + block_in_place」。

**后果**：`block_in_place` 只能缓解、不能消除 worker 占用；P2 是并行度的前置条件。

### ADR-07 并行写盘：P1 文件锁，P2 串行与冲突提示，P4 worktree（A）

**决策**：P1 在 `crates/workspace/src/fs_ops.rs` 加进程级**逐文件写锁**（路径 → Mutex，30s 超时，超时回可回灌错误）；P2 再加「同一 run 内写串行 + 跨 run 冲突提示」；worktree 隔离放 P4，按 git 仓库能力启用。

**理由**：worktree 成本高（merge、gitignored 文件、UI 心智），先把「不互相覆盖」做对。

### ADR-08 事件带序号、默认脱敏与截断（A）

**决策**：每条 Agent 事件带 `run_id + seq`；工具参数与结果经 `redact_value` 脱敏，单字段 >16 KB 截断并标 `truncated`；UI 按 `seq` 排序与幂等去重。

### ADR-09 协议 1.1，纯加法（A）

**决策**：`PROTOCOL_VERSION` 升到 `1.1`；只加字段 / 方法 / 事件，不改既有语义。握手仍按「major 相同即可通信」，旧外壳拿不到新能力时按 `core.hello` 能力清单降级。**唯一例外**：`agent.stop` 从 P1 起默认连子 run 一起停——P1 之前不存在子 run，对旧行为无可观测影响；在协议文档里写明这条默认值变化。

### ADR-10 技能格式兼容 `SKILL.md`（P3，建议 A）

**决策**：`.aiide/skills/<name>/SKILL.md` + YAML frontmatter（`name/description/allowed-tools`），正文即指令；同时读 `~/.aiide/skills`。不新造格式，方便从 Claude Code / DSH 迁移。

---

## 3. 目标架构

### 3.1 分层

```text
┌──────────────────────── 外壳（Electron / React） ────────────────────────┐
│ ChatPanel（统一时间线）  AgentTeamPanel（运行树）  PlanPanel（待办）       │
│ ApprovalInbox（全局）    RunDetail（步骤/工具/产物）  CommandPalette（/）  │
└───────────────▲──────────────────────────────────▲──────────────────────┘
        agent.* 方法 / 事件                session.*（消息回放）
┌───────────────┴──────────────────────────────────┴──────────────────────┐
│ crates/core：AgentRuntime（launch / spawn / cancel / list / persist）      │
│   ├─ agent_api.rs      协议处理器（参数校验、响应）                        │
│   ├─ agent_runtime.rs  运行编排（profile、树、并发闸门、事件、落库）        │
│   ├─ agent_tools.rs    编排工具（spawn/wait/list/send/todo）              │
│   └─ agent_events.rs   事件映射（seq/脱敏/截断）                          │
└───────▲───────────────▲──────────────────▲──────────────────▲───────────┘
        │               │                  │                  │
┌───────┴──────┐ ┌──────┴───────┐ ┌────────┴───────┐ ┌────────┴─────────┐
│ crates/agent │ │ crates/store │ │ crates/llm     │ │ MCP / 插件 / LSP │
│ loop/profile │ │ agent_run    │ │ Provider       │ │ 已有注入点复用    │
│ filter/event │ │ message 扩展  │ │ 流式/计数       │ │                  │
└──────────────┘ └──────────────┘ └────────────────┘ └──────────────────┘
```

### 3.2 模块与文件

| 模块 | 动作 | 说明 |
|---|---|---|
| `crates/agent/src/profile.rs` | 新增 | `AgentProfile / ToolFilter / PermissionMode / ContextPolicy` + 内置预设 |
| `crates/agent/src/event.rs` | 新增 | `RunEvent` / `RunEventSink`；runner 只依赖 trait，不依赖 core |
| `crates/agent/src/registry.rs` | 改 | `ToolContext` 增 `scope: Option<&RunScope>`；`filtered(&ToolFilter)`（消费 self）、`specs()` 不变 |
| `crates/agent/src/runner.rs` | 改 | 发 step/tool 事件；只读工具并行（P2）；`registry.dispatch` 外层包 `block_in_place` |
| `crates/core/src/agent_runtime.rs` | 新增 | 运行树、并发闸门、profile 解析、上下文、落库、恢复扫描 |
| `crates/core/src/agent_tools.rs` | 新增 | `spawn_agent / wait_agent / list_agents / send_message`（P1）、`todo_write`（P2） |
| `crates/core/src/agent_events.rs` | 新增 | 事件映射 + 脱敏 + 截断 + seq |
| `crates/store/src/repo/settings.rs` | 新增（P1） | `setting` 表的 get/set（写审批开关等） |
| `crates/core/src/agent_api.rs` | 改 | 保留 handler，运行逻辑迁出；`agent.list` 接线 |
| `crates/core/src/state.rs` | 改 | 持 `Arc<AgentRuntime>`；启动时清理 stale run |
| `crates/core/src/context.rs` | 改 | `build_run_messages(...)`：历史窗口 + refs + 规则 + profile 提示 |
| `crates/core/src/checkpoint.rs` | 改 | `SnapshotMeta` / `CheckpointView` 增 `run_id`（`serde(default)`），S5 的回滚归属有据可查 |
| `crates/store/migrations/0005_agent_run.sql` | 新增 | `agent_run` 表 + `message` 三列（`agent_id/run_id/is_subagent`）+ `setting` 表 + 索引 |
| `crates/store/src/repo/agent.rs` | 新增 | run 的 CRUD / 列表 / 中断扫描 |
| `crates/store/src/repo/message.rs` | 改 | 读写 `agent_id / run_id / is_subagent`（`MESSAGE_COLUMNS`、`MessageRow`、`Message`/`NewMessage`） |
| `crates/store/src/repo/session.rs` | 改 | 删除会话时先取消/等待在途 run 再清 run；分叉时复制 `agent_id/is_subagent`、清 `run_id` |
| `crates/protocol/src/{methods,dto,error}.rs` | 改 | 方法/事件/DTO/错误码 4101–4108 |
| `apps/desktop/src/renderer/src/timeline.ts` | 新增 | 纯函数：消息 → 时间线条目（含工具卡片配对） |
| `apps/desktop/src/renderer/src/agent-team-store.ts` | 新增 | 运行树、选中、恢复、审批计数 |
| `apps/desktop/src/renderer/src/components/{ToolCallCard,AgentTeamPanel,PlanPanel,RunDetail}.tsx` | 新增 | UI 组件 |
| `apps/desktop/src/renderer/src/{ai-store,ChatPanel,App,ActivityBar,store}.ts*` | 改 | 统一时间线、模式切换、活动栏入口 |
| `apps/desktop/src/main/policy.ts`、`apps/desktop/src/shared/methods-contract.test.ts` | 改 | 新方法白名单与契约计数 |
| `crates/core/tests/agent_flow.rs`、`tests/common/mock_provider.rs` | 新增 | 离线端到端 |

### 3.3 数据模型

#### 3.3.1 Rust 侧

```rust
// crates/agent/src/profile.rs
pub struct AgentProfile {
    pub id: String,                 // "lead" / "explore" / ...（预设 id，也是默认 agent_id）
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub model: Option<ModelRef>,    // Some = 覆盖本次请求的模型；None = 用 agent.start 的 model_ref
    pub tool_filter: ToolFilter,
    pub permission: PermissionMode, // ReadOnly | Standard | AcceptEdits
    pub orchestrator: bool,         // true 才注入 spawn/wait/list/send 工具
    pub limits: RunLimits,
    pub context: ContextPolicy,     // history_messages / history_tokens / include_rules
}

pub struct ToolFilter { pub allow: Option<Vec<String>>, pub deny: Vec<String> }
// allow=None 全量；支持精确名与后缀通配（"mcp__github__*"）；deny 优先

pub struct RunScope {
    pub run_id: String,
    pub agent_id: String,           // 本次运行的身份，默认取 profile.id；同 profile 多个实例用 "explore#2"
    pub profile_id: String,         // 预设 id
    pub parent_run_id: Option<String>,
    pub session_id: Option<String>,
}
```

`agent_id` 与 `profile_id` 的分工：`profile_id` 决定「用哪套提示/工具/权限」，`agent_id` 是「树里这一份实例是谁」。内置预设一一对应时二者相同；同一 Lead 同时派两个 `explore` 时第二个是 `explore#2`，团队树与消息徽标按 `agent_id` 区分。

`ToolContext`（定义在 `crates/agent/src/registry.rs:17`）增 `pub scope: Option<&'a RunScope>`；`ToolContext::new()` 不变，新增 `with_scope()`，全部既有工具与测试零改动。

```rust
// 协议侧视图（crates/protocol/src/dto.rs）
pub struct AgentRunView {
    pub run_id: String,
    pub parent_run_id: Option<String>,
    pub session_id: String,
    pub agent_id: String,
    pub profile_id: String,
    pub status: AgentRunStatus,       // 新增 Running / Interrupted
    pub goal: String,
    pub summary: Option<String>,
    pub steps: u32,
    pub usage: Option<serde_json::Value>,   // 沿用现有 usage JSON 口径（prompt/completion tokens）
    pub artifacts: Vec<AgentArtifact>,
    pub created_at_ms: i64,
    pub finished_at_ms: Option<i64>,
}

pub struct AgentArtifact { pub id: String, pub kind: String, pub title: String, pub path: Option<String> }

#[serde(rename_all = "snake_case")]
pub enum AgentTaskStatus { Pending, InProgress, Done }
pub struct AgentTask { pub id: String, pub title: String, pub status: AgentTaskStatus, pub owner: Option<String> }
```

`AgentRunStatus` 增 **`Running`** 与 **`Interrupted`**：前者只出现在 `agent.list/get`（在途运行），`agent.finished` 永远不会发它；后者只由启动扫描写入。TS 侧联合类型与所有 `Record<AgentRunStatus, string>` 必须同步补分支，否则编译直接失败。

`agent.start` 的 `model_ref` **保持必填**：`profile.model = None` 表示「用请求里的 model_ref」，不是「不用模型」；`profile.model = Some` 时覆盖它并校验 provider。回执改为 `{ run_id, session_id?: string|null, user_message_id?: string|null }`（无 Store 时后两者为 null）。

#### 3.3.2 表结构（迁移 0005）

```sql
-- 0005_agent_run.sql（纯加法；迁移前自动备份 sessions.db 为 sessions.db.bak）
ALTER TABLE message ADD COLUMN agent_id TEXT;
ALTER TABLE message ADD COLUMN run_id   TEXT;
ALTER TABLE message ADD COLUMN is_subagent INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS idx_message_run ON message (run_id, created_at);

CREATE TABLE IF NOT EXISTS agent_run (
    id                TEXT    PRIMARY KEY,
    parent_run_id     TEXT    REFERENCES agent_run (id) ON DELETE SET NULL,
    session_id        TEXT    NOT NULL REFERENCES session (id),
    workspace_path    TEXT,
    agent_id          TEXT    NOT NULL,
    profile_id        TEXT    NOT NULL,
    status            TEXT    NOT NULL,   -- running|completed|failed|cancelled|interrupted
    goal              TEXT    NOT NULL,
    summary           TEXT,
    steps             INTEGER NOT NULL DEFAULT 0,
    prompt_tokens     INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    usage_json        TEXT,
    artifacts_json    TEXT NOT NULL DEFAULT '[]',
    plan_json         TEXT NOT NULL DEFAULT '[]',
    created_at        INTEGER NOT NULL,
    finished_at       INTEGER
);
CREATE INDEX IF NOT EXISTS idx_agent_run_session ON agent_run (session_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_agent_run_parent  ON agent_run (parent_run_id, created_at);
CREATE INDEX IF NOT EXISTS idx_agent_run_status  ON agent_run (status);

-- 通用设置：先服务「写审批模式」，后续技能/团队开关复用。
CREATE TABLE IF NOT EXISTS setting (
    key        TEXT    PRIMARY KEY,
    value      TEXT    NOT NULL,
    updated_at INTEGER NOT NULL
);
```

**语义约定**：

- `message` 仍是一张表：Agent 消息写 `agent_id` / `run_id` / `is_subagent`，普通对话前两列为 NULL、`is_subagent=0`；分页/导出/分叉逻辑不分叉。
- `is_subagent` 是**上下文准入标记**：子 run（spawn 出来的）写 1，主 run 与聊天写 0；历史装配只看 `is_subagent=0`，不靠 JOIN run 树判断。这样分叉后即使 `run_id` 被清空，子 run 的中间消息也不会污染新一轮上下文。
- `agent_run.workspace_path` 存路径而非 `workspace_id`：后者每次打开工作区都会变，重启后无法恢复；路径只用于展示与归属。
- **删除会话**：先取消并等待该会话的在途 run 结束（最多 5s），再在同一事务里 `DELETE FROM agent_run WHERE session_id = ?`（子 run 由 `ON DELETE SET NULL` 自洽），最后删消息与会话。顺序反了会在 FK 上撞车：run 还在写消息时删 session 必然失败。
- **分叉**：复制消息时保留 `agent_id` / `is_subagent`、把 `run_id` 置 NULL（子 run 不属于新会话）；`agent_run` 不复制。
- **重启扫描**：内核启动时把 `status='running'` 全部改为 `interrupted` 并写 `finished_at`。
- **消息视图**：`MessageView` 增 `agent_id` / `run_id`（可选），`session.messages` 与导出原样带上；`is_subagent` **不对外暴露**（只服务历史装配的 WHERE 条件）。旧客户端忽略未知字段。
- **检查点过滤**：`CheckpointView` 增 `run_id` 后，`checkpoint.list` 若仍只有 workspace/limit/offset，S5 的「按 run 找检查点」就没有查询入口；P0-05 同时给 `checkpoint.list` 增可选 `run_id` 过滤（纯加法）。
- **分叉/导出**：导出 Markdown 时在 Agent 消息前加 `> [lead]` 标注；普通对话不受影响。

### 3.4 协议增量

#### 3.4.1 方法

| 方法 | 阶段 | 参数 | 结果 |
|---|---|---|---|
| `agent.start`（改） | P0 | 增 `workspace_id?`、`profile_id?`、`history_limit?`；`parent_run_id` **不进公开参数**，只在内核 `RunSpec` 里由 spawn 工具设置；`model_ref` 仍必填 | 增 `session_id?`、`user_message_id?`（均可为 null） |
| `agent.list`（新） | P0 | `{ session_id?, workspace_path?, limit? }` | `{ runs: AgentRunView[] }` |
| `agent.get`（新） | P1 | `{ run_id }` | `{ run, children }` |
| `agent.send`（新） | P1 | `{ run_id, text }` | `{ ok }`（在下一轮边界注入） |
| `agent.stop`（改） | P1 | P1 起默认连子 run 一起停（树级）；P2 增 `include_children?`（默认 true）供 UI 选择只停自己 | 不变 |
| `agent.decide` | 不变 | — | — |

#### 3.4.2 事件

| 事件 | 阶段 | 载荷（关键字段） | 时机 |
|---|---|---|---|
| `agent.started` | P0 | `run_id, parent_run_id?, session_id?, agent_id, profile_id, goal, mode` | 受理后、首轮前 |
| `agent.step` | P0 | `run_id, seq, step, phase(thinking/tool/final)` | 每轮开始 / 模型返回 |
| `agent.tool_call` | P0 | `run_id, seq, call_id, tool, args(脱敏≤16KB), risk` | 闸门裁决后、执行前 |
| `agent.tool_result` | P0 | `run_id, seq, call_id, ok, summary, duration_ms, truncated, code?` | 工具返回后 |
| `agent.finished`（改） | P0 | 增 `usage?, artifacts?: AgentArtifact[], parent_run_id?` | 收尾（含取消/失败） |
| `agent.approval_required`（改） | P0/P2 | 增完整 `args`（脱敏/截断）与 `deadline_ms` | 需要用户裁决时 |
| `agent.message` | P1 | `run_id, seq, from, to, text(≤4KB)` | 父子消息 / 用户 steer |
| `agent.plan` | P2 | `run_id, tasks:[{id,title,status,owner?}]` | todo 变更 |
| `agent.delta` | P1（可选） | `run_id, seq, text`（50ms 批量） | 文本增量（默认关） |

统一约束：`seq` 每 run 单调递增；`finished` 之后不再有任何该 run 的事件；事件载荷经 `redact_value` 与 16 KB 截断。`artifacts` 在 P0 恒为 `[]`，P2 起填「检查点 id + 变更文件」的 `AgentArtifact`（`kind = checkpoint|diff|test-report`），P5 由 `present` 扩充 `kind`，**不换类型**（避免破坏性变更）。

**审批载荷**：现有 `agent.approval_required.args` 只带 `path` / `command`（`approval_args` 仅从 `ApprovalRequest` 取这两样）。写盘改成默认 `Ask` 后，盲批不可接受：`ToolCall` 增 `args_json: Option<String>`（由 `gate_call` 从原始参数序列化，保持 `ApprovalRequest` 的 `Eq`），`ApprovalRequest` 透传，`approval_args` 解析后回填完整参数（脱敏 + 16 KB 截断）。审批卡至少能看到 `path` + 内容预览 / `old_string`→`new_string`；P2 起再在卡上算 unified diff。

#### 3.4.3 错误码

新增 4101–4108（4xxx 段现只有 4001/4002）：

| 码 | 含义 | 何时 |
|---|---|---|
| 4101 | `AGENT_PROFILE_UNKNOWN` | `profile_id` 不在注册表 |
| 4102 | `AGENT_RUN_NOT_FOUND` | `agent.get` / `agent.send` 找不到；`agent.stop` 仍保持幂等 `ok:false`，不报 4102 |
| 4103 | `AGENT_DEPTH_EXCEEDED` | spawn 超过深度 2 |
| 4104 | `AGENT_CHILDREN_LIMIT` | 单 Lead 子 run 超上限（默认 4） |
| 4105 | `AGENT_RUN_LIMIT` | 总并发超上限（默认 8） |
| 4106 | `AGENT_TOOL_FILTERED` | 模型调了 profile 未授权的工具 |
| 4107 | `AGENT_WRITE_LOCKED` | 写锁 30s 未拿到 |
| 4108 | `AGENT_HISTORY_OVERFLOW` | 历史超预算且压缩后仍超限 |

> 呈现位置不同：`4101/4102/4108` 是 **JSON-RPC 错误**（请求当场失败）；`4103–4107` 是 **工具级错误**（写进 tool result 回灌模型，工具卡片按码显示人话）。落点必须新增：`crates/agent/src/error.rs` 增 `AgentError::ToolCode { code: ErrorCode, message: String }`（`is_fatal = false`），`tool_error_message` 文本前缀 `[4106] …`，`agent.tool_result` 事件带 `code: Option<i32>`；否则「工具级错误码」只是文档里的说法，模型与 UI 都读不到。

### 3.5 运行时流程

```text
agent.start
  ├─ 校验参数 / 解析 profile（缺省 lead）/ 取 workspace_id 或活动工作区
  ├─ 取 Provider（同现有 2005「未配置/不可用」口径）
  ├─ ensure session（null 则先建一个内存候选，成功受理后再落库）
  ├─ 读已有历史 → 组装 messages：
  │     profile.system_prompt
  │   + 渲染后的 @引用（system）
  │   + 规则文件（P3；先空）
  │   + 历史窗口（is_subagent=0；按配对与预算裁剪）
  │   + 本次 goal（user，最后一条）
  ├─ 组装成功后才 append user message（避免 4108 时留下一条重复用户消息）
  ├─ 注册 run（parent/depth/children/seq）→ emit agent.started
  └─ tokio::spawn(drive_run)
        for step:
          emit agent.step(thinking)
          model.complete(messages, tools=filtered specs)
          append assistant message（含 tool_calls）
          emit agent.step(tool)
          for call in tool_calls:            # P0 串行，P2 只读并行
            ruling = gate(...)
            emit agent.tool_call(args, risk)
            if Ask → 发 approval_required，等 decide / 超时（120s）
            block_in_place(dispatch)
            append tool message
            emit agent.tool_result
          if no tool_calls → break
        update agent_run(status, steps, usage)
        emit agent.finished(usage, artifacts)
```

**子 run（P1）**：

```text
lead 调 spawn_agent(profile, goal, refs?)
  → runtime.spawn_child(parent=RunScope, ...)
      ├─ 校验深度/子数/总并发
      ├─ 子 run：无历史（spawn 语义）、独立 gate、独立 checkpoint、继承 workspace
      ├─ 立即返回 { run_id, status:"started" }
  → lead 调 wait_agent(run_id, timeout≤60s)
      ├─ 子 run 完成 → 返回 { status, summary, usage, artifacts }
      └─ 超时 → 返回 { status:"running" }，lead 可继续干活或再等
```

**运行树不变量**：

1. 父 run 收尾（completed / failed / cancelled）时，若仍有子 run 在跑，默认**一并取消**并各发一条 `agent.finished(cancelled)`；避免父已交付、子还在偷偷写盘。
2. `wait_agent` / `send_message` 只接受**后代** run：拿别人的 `run_id` 回 4102，不泄露其他会话的运行存在性。
3. 子 run 的 `session_id` 与父相同、`is_subagent=1`；它的 `agent.finished` 只回摘要与产物，不回全文。
4. `agent.list` 只列当前会话（或指定 `workspace_path`）的 run；跨会话不可见。

### 3.6 上下文策略

| 来源 | 规则 |
|---|---|
| 角色提示 | `profile.system_prompt` 一条 system |
| `@引用` | 沿用 `context::render`，8000 token 预算；放角色提示之后 |
| 规则文件（P3） | `AGENTS.md` / `.aiide/rules.md`，按「内层覆盖外层」只读注入 |
| 会话历史 | 默认最近 40 条 / 12000 token；从最新往回取，**丢弃不完整工具交换**（assistant.tool_calls 与 tool 结果必须成对），且**只取 `is_subagent=0` 的消息**：子 run 的中间消息不回灌主上下文，它们以「工具结果摘要」的形式进入 |
| 当前目标 | 由 `agent.start` 的 `goal` 作为最后一条 user 消息追加；历史窗口只取**本次之前**的消息，不重复读它 |
| 子 Agent | `spawn` 默认 `history_messages=0`；`fork`（P2）继承父会话已完成轮次 |
| 压缩 | 超预算先丢最旧的完整轮次；仍超则回 4108，不做「静默截半条工具结果」 |

### 3.7 并发与写安全

| 机制 | P0 | P1 | P2 |
|---|---|---|---|
| 单 run 工具串行 | ✅ | ✅ | 只读并行、写串行 |
| 工具执行不阻塞 async worker | `block_in_place` | `block_in_place` | 压测后决定：总并发限流，或 Arc 改造 + 执行池 |
| 总并发 / 子并发 / 深度 | — | 8 / 4 / 2 | 可配（设置页） |
| 跨 run 文件写锁 | — | 逐文件 Mutex（30s） | + 同 run 写串行、冲突提示 |
| 取消 | 单 run | `agent.stop` 树级 | 工具执行中可中断（协作式） |
| 检查点 | 每 run 一个 recorder | 子 run 独立 recorder | 回滚按 run 归属，冲突拒绝 |
| 事件背压 | `seq` + UI 去重 | 文本批量 50ms | 每 run 限速（>200 事件/s 丢弃 delta） |

### 3.8 权限模型

| 层 | 规则 |
|---|---|
| Profile | `ReadOnly`（无写工具、无命令）、`Standard`（每次写盘需裁决，可「始终允许」；命令每次问）、`AcceptEdits`（写盘不问，命令仍问） |
| 注册表 | `ToolFilter` 裁剪；`ReadOnly` 的 specs 里根本没有 `write/edit/create/apply_diff/run_command` |
| 闸门 | 既有四动作保留；`deny_tools` 作为第二道防线；`allow_always` 按「工具 + 目录 / 程序」记忆 |
| 路径 | `PathGuard` 不变；子 run 继承同一 workspace 根，不能越界 |
| 审批 | 每 run 一个 `PeerDecider`；事件带 `run_id/agent_id`；载荷含完整工具参数（脱敏/截断）；UI 全局收件箱 |
| 审计 | 新增 `agent.run.started/finished`、`agent.tool.denied`、`agent.spawn`、`agent.cancel` 五类 |

### 3.9 UI 信息架构

**模式与路径**

| 模式 | 走哪条路径 | profile / 工具 |
|---|---|---|
| Chat | `llm.chat_stream`（现状） | 无工具；外壳落库 |
| Plan | `agent.start` | `plan`：read/list/grep，只读 |
| Agent | `agent.start` | `coder`：读写 + 命令 |
| Team | `agent.start` | `lead`：全量 + 编排工具 |

协议里的 `mode` 仍是 `chat/agent/inline` 三值（`dto.rs:1363-1371`），**不新增枚举**：Plan/Team 是 UI 概念，用 `profile_id` 表达（`plan` / `lead`），`mode` 统一发 `agent`。这样旧客户端与 `agent.finished` 的消费方都不用改。发送分流：Chat 走现有 `sendMessage`（先落库再开流）；Plan/Agent/Team 走 `startAgentTurn`——**不先落库**，等 `agent.start` 回执带回 `session_id/user_message_id` 后再插入本地时间线。这样用户消息只写一次（内核侧），不会出现两条。

**侧栏布局**

```text
侧栏（活动栏新增「Agent 团队」）
├─ 对话（统一时间线）
│   ├─ 模式：Chat | Plan | Agent | Team
│   ├─ 每条助手消息：Agent 徽标（lead/explore/...）+ 模型徽标
│   ├─ 工具卡片：工具名 / 参数摘要 / 状态 / 耗时 / 结果折叠（默认收起）
│   ├─ 运行头：目标 / 状态 / 步数 / 停止
│   └─ 底部：@引用、发送、停止
├─ 团队（运行树）
│   ├─ Lead → 成员（缩进 + 状态点）
│   ├─ 点成员 → 右侧详情（步骤、工具、审批、用量、产物）
│   └─ 计划（当前 run 的 todo，P2）
└─ 全局
    ├─ 审批收件箱（右下浮层，显示倒计时/风险，任何视图都可见）
    ├─ 命令：/plan /team /agent /stop（P3）
    └─ 刷新/重启：`agent.list` 恢复；`running` 标 `interrupted`
```

**时间线模型**（`timeline.ts`，纯函数）：

```ts
type TimelineItem =
  | { kind: 'message'; id: string; role: 'user'|'assistant'; text: string;
      status: 'done'|'streaming'|'error'; agentId?: string; modelRef?: ModelRef;
      messageId?: string|null }
  | { kind: 'tool'; id: string; runId: string; callId: string; tool: string;
      args: unknown; risk: 'low'|'medium'|'high';
      status: 'pending'|'running'|'ok'|'error'; summary?: string; durationMs?: number }
  | { kind: 'run'; id: string; runId: string; agentId: string; profileId: string;
      status: 'running'|'done'|'failed'|'cancelled'|'interrupted'; steps: number }
```

- 会话回放：assistant 消息的 `tool_calls[]` 逐个生成 `tool` 项；后续 `role=tool` 消息按 `tool_call_id` 回填，不再单独成气泡。
- **子 run 折叠**：时间线按 `run_id` 分组；非根 run 默认折叠成一张「成员运行」卡（Agent 名 / 状态 / 步数 / 摘要），点开看子时间线。否则 4 个成员的工具调用会把主对话冲垮。
- 实时：`agent.tool_call` 建卡、`agent.tool_result` 回填、`agent.finished` 收口；`llm.delta` 只更新最后一条 streaming 消息。
- 顺序：实时事件按 `seq` 插入；历史按 `created_at, rowid`。
- Plan → 执行：用户在计划面板点「执行」时，把计划全文作为 goal 前缀、切到 `lead`/`coder`，**不**复用 plan run 的上下文（避免把只读探索的全文带进执行）。

### 3.10 技能 / 规则 / hooks（P3 预留）

| 扩展 | 接口 | 阶段 |
|---|---|---|
| 技能 | `.aiide/skills/<id>/SKILL.md` + frontmatter；`/skill` 触发；描述进系统提示 | P3 |
| 规则 | `AGENTS.md` / `.aiide/rules.md`；注入顺序：用户 → 工作区 → 子目录 | P3 |
| hooks | `.aiide/hooks.json`：`pre_tool_use` / `post_tool_use`；stdin JSON，stdout 裁决；超时 30s | P3 |
| 插件贡献技能 | 插件清单增 `skills[]`；安装后进技能注册表（不进 Agent 工具） | P3 |
| goal / 定时 | `goal` 表 + 自动续跑；`schedule.*` 复用 RFC5545 语义 | P4 |

---

## 4. WBS 任务拆解

### 4.1 拆解规则

- **编号**：`M9-P<阶段>-<序号>`，一个任务一次提交（或一组紧邻提交），可独立验收。
- **粒度**：0.5–3 人日；超过 3 人日的拆开；少于 0.5 的并入相邻任务。
- **每个任务必须写清**：目标、改动面、依赖、验收命令、回滚方式。
- **DoD（所有任务共用）**：`cargo fmt --check` + `cargo clippy -D warnings` + 相关 `cargo test` + `pnpm typecheck` + `pnpm test` 通过；协议变更同步 4 处（Rust 常量 / `shared-types` / `methods-contract.test.ts` / `policy.ts`）；文档回写；无新增 clippy 例外。
- **车道**：K = 内核（Rust/协议/存储/测试脚手架）；U = 外壳（TS/React）；T = 文档/门禁（可兼）。

### 4.2 P0：对话合一 + 可观测地基（≈23 人日）

> 目标：先把「一条会话、一个模型、一套事件、可恢复」做扎实；不引入子 Agent。P0 结束时 S1 可验收。

| ID | 任务 | 人日 | 车道 | 依赖 | 验收 |
|---|---|---|---|---|---|
| P0-01 | 决策冻结与分支 | 0.5 | T | — | ADR-01..10 勾选；开 `feat/m9` 分支；风险台账建立 |
| P0-02 | 协议增量（方法/事件/DTO/错误码） | 2.0 | K | P0-01 | `IMPLEMENTED=98`；4 处同步；`cargo test -p ai-ide-protocol`、`pnpm test methods-contract` |
| P0-03 | 存储：迁移 0005 + 仓储 + 备份 | 2.5 | K | P0-02 | 迁移在 0004 库上升级；run CRUD/列表/中断扫描；`setting` 表；删除/分叉语义；`cargo test -p ai-ide-store` |
| P0-04 | 上下文组装 v2（历史 + 引用 + 预算） | 2.0 | K | P0-03 | 配对完整、预算裁剪、空历史/子 run 分支；`cargo test -p ai-ide-core context::` |
| P0-05 | AgentRuntime 抽取 + 消息落库 + 自动建会话 | 3.0 | K | P0-03/04 | 启动建会话、追加 user/assistant/tool；`agent.start` 回执含 `session_id/user_message_id`；启动扫描标 interrupted |
| P0-06 | 事件面（sink + seq + 脱敏/截断） | 2.5 | K | P0-05 | 4 类事件顺序正确；finished 后无事件；16KB 截断；单测 |
| P0-07 | 测试脚手架：mock provider + agent_flow（≥6 场景） | 2.5 | K/T | P0-06 | 离线跑通：多轮续聊、工具事件、落库、审批拒绝、取消、重启恢复 |
| P0-08 | UI 时间线模型 + 工具卡片 + Agent 徽标 | 3.5 | U | P0-02 | `timeline.ts` 纯函数测试；ChatPanel 内联卡片；会话回放含工具；无重复气泡 |
| P0-09 | UI 审批收件箱 + 运行恢复 + 模式切换 | 2.5 | U | P0-08/05 | 切视图不丢审批；刷新 `agent.list` 恢复；Chat/Agent 切换；停用旧 AgentPanel 目标框 |
| P0-10 | 文档回写（89→98、25→64、diff 审批、协议事件） | 0.5 | T | P0-06 | README/00/03/04/25 一致；CI 有方法数断言 |
| P0-11 | 门禁与 e2e 迁移 | 1.0 | K/T | 全部 | `pnpm verify:ci` 全绿；`e2e:m4` 跑通（脚本对任何询问自动 `allow_once`，任务 2 不断言审批次数，无需改断言）；S1 手工验收 |
| P0-12 | 发布 0.2.0-alpha.1 | 0.5 | T | P0-11 | 打包 + 干净 profile 冒烟；回滚脚本演练 |

**关键实现说明**

- **P0-02**：`AgentStartParams` 新字段全部 `#[serde(default)]`；`AgentRunStatus` 增 `Interrupted`；`AgentFinishedEvent` 加字段必须带 `serde(default)` 以兼容旧事件消费方。`agent.list` 进白名单时理由写「只读查询，不含路径写入」。
- **P0-03**：迁移备份放在 **`Store::connect`**（那里才有路径；`migrate()` 本身没有路径参数）：执行 `MIGRATOR.run` 前，用临时连接读 `_sqlx_migrations` 最大版本，低于 5 时把 `sessions.db`（WAL 模式连同 `-wal` / `-shm`）复制为 `sessions.db.bak-<ts>`；备份失败则不装 Store（`core::run` 按 5002 `STORE_UNAVAILABLE` 处理，不静默继续）。仓储层新增 `AgentRunRepo`，提供 `insert / update_status / finish / list_by_session / list_running / mark_interrupted / delete_by_session`。分叉逻辑在 `repo/session.rs::fork_session`（不是 `fork`）内改，必须有「fork 后消息数一致、run 不复制、run_id 为 NULL、`is_subagent` 保留」的测试。`MessageView` 增 `agent_id/run_id`，`MessageRow`/`MESSAGE_COLUMNS`/导出同步。**既有测试** `crates/store/tests/persistence.rs` 断言迁移数 4，需改为 5。
- **P0-04**：历史装配函数签名建议 `fn build_run_messages(store: &Store, spec: &RunSpec, refs: Option<String>, rules: Option<String>) -> Result<Vec<ChatMessage>, AgentError>`；裁剪算法必须保证「assistant.tool_calls 与对应 tool 消息成对」，从最旧处整轮丢弃。预算按 `profile.context.history_tokens`，估算用 `crates/llm` 现有计数。
- **P0-05**：`agent_api::start` 只做解析/校验/响应；`AgentRuntime::launch` 负责装配上下文、建会话、落 user 消息、注册、spawn。`AgentRuntime` 持 `store: Option<Store>`；无库时 `user_message_id/session_id` 回 null 并 `warn!`，运行继续。启动扫描放在 `core::run()` 初始化 Store 之后。检查点元数据同时补 `run_id`（`CheckpointRecorder` 本来就知道 run，只是没落盘）。**UI 必须传会话**：`agent-store.ts` 的 `StartRunInput` 增 `sessionId`，`startRun` 不再硬编码 `session_id: null`，ChatPanel 传当前活动会话；否则每一轮都会新建会话，S1 必然失败。
- **P0-06**：`RunEventSink` 放 `crates/agent`，`RunEvent` 用 `serde` 可序列化枚举；core 的 sink 做 `seq` 与协议映射。`agent.tool_call.args` 走 `redact_value`；`summary` 截断 16 KB。事件发送失败不影响运行（`warn!`）。**审批载荷**：`ToolCall` / `ApprovalRequest` 增 `args_json`，`approval_args` 从它回填完整参数（见 §3.4.2），否则写盘审批只能看到路径。
- **P0-07**：mock provider 用 `std::net::TcpListener` 起本地 HTTP，按脚本返回 SSE；脚本与请求记录存 `Arc<Mutex<...>>`，测试断言「第二轮请求包含第一轮工具消息」。6 个场景见 §6.2。
- **P0-08**：`ai-store` 的 `bubbles` 改为 `timeline`（保留 `bubbles` 兼容层到 P1 结束）；`session-store::bubblesOf` 改为 `timelineOf`。新增 `ToolCallCard`（参数折叠 / 状态 / 耗时 / 结果 / 错误码人话）；`AgentBadge` 显示 profile 名与模型。**分页配对**：会话默认页是 `DEFAULT_MESSAGE_PAGE = 200`（不是 50），若页首是 `tool` 消息、其对应 assistant 在上一页，则该卡片显示「结果未加载（点加载更早）」而不是孤立气泡；实现上多取 1 条探测，或按 `tool_call_id` 聚合后再截断。
- **P0-09**：`ApprovalOverlay` 从「只渲染 plugin-host」改为「渲染全部未裁决询问」，按 run 分组；AI 侧栏内联卡片保留但只读镜像（避免双裁决）。恢复走**现有 `initAi()` 的订阅链路**（`ai-store` 已把 `agent.*` 分发给 `agent-store`），只补一次 `agent.list` 拉取，不新增第二套 `initAgents` 订阅。回执的 `session_id` 与当前活动会话不同时，切到该会话并刷新列表。

### 4.3 P1：Agent Profile + 串行子 Agent（≈15.5 人日）

> 目标：S2 验收。Lead 能派 1–2 个只读子 Agent 并拿回摘要；工具裁剪在 schema 层生效。

| ID | 任务 | 人日 | 车道 | 依赖 | 验收 |
|---|---|---|---|---|---|
| P1-01 | `AgentProfile` 注册表 + 5 个内置预设 | 2.0 | K | P0-05 | 未知 profile 回 4101；预设工具/提示/限制可查；单测 |
| P1-02 | `ToolFilter` + `Registry::filtered` | 1.5 | K | P1-01 | 只读 profile 的 specs 无写工具；`mcp__*` 通配匹配；单测 |
| P1-03 | profile 感知运行（提示/模型/limits/权限模式）+ 写审批开关 | 2.0 | K | P1-01/02 | `agent.start` 带 `profile_id`；`setting` 里 `ask/auto` 生效；产物与行为差异可测 |
| P1-04 | 运行树 + 并发闸门 + 树级取消 | 2.0 | K | P0-05 | 父子/深度/子数；`agent.stop` 停整棵树；单测 |
| P1-05 | 编排工具：`spawn_agent / wait_agent / list_agents / send_message` | 3.0 | K | P1-03/04、P0-06 | 子 run 立即返回；wait 超时；结果只回摘要；工具执行不卡 worker |
| P1-06 | 协议：`agent.get` / `agent.send` + `agent.message` 事件 | 1.0 | K | P1-05 | 4 处同步；`IMPLEMENTED=100`；契约测试 |
| P1-07 | 团队视图（只读树 + 运行详情） | 2.0 | U | P1-06 | 树/状态/步数/审批数；点成员看步骤与工具；刷新恢复 |
| P1-08 | 只读强制与安全用例 | 1.0 | K/T | P1-02/05 | 脚本让 explore 调 write → 4106；`agent_flow` 增 2 场景（§6.2 第 7、8 条） |
| P1-09 | 文档 + 门禁 | 1.0 | T | 全部 | `verify:ci` + S2 手工验收；文档回写 |

**关键实现说明**

- **P1-01**：首批预设（提示词进 `crates/agent/src/profile.rs`，不散落在 core）：
  `lead`（全量 + 编排工具，`orchestrator: true`）、`explore`（read/list/grep；MCP 工具默认不进只读预设，按 Server 显式白名单）、`plan`（read/list/grep；P2 起 + `todo_write`）、`coder`（读写 + 命令）、`reviewer`（read/list/grep；要看 diff 时用 `run_command` 跑 `git diff`，逐次审批）。
- **P1-02**：`filtered` 消费 `ToolRegistry`，避免 trait object 克隆；MCP/插件工具名在注入后过滤。注册表同时记一份 `blocked: HashMap<String, String>`（被裁工具名 → 原因）。runner 在「未知工具」之前先查 `blocked`：命中回 4106（可回灌，模型会换合法工具），未命中才是真的未知工具。这样既保证 schema 里没有写工具，又能给模型一个可纠正的错误，而不是让它反复猜工具名。
- **P1-04**：`AgentHub` 增 `parent`、`children: Vec<String>`、`depth`、`seq`；`RunEntry` 用 `Arc<Mutex<...>>` 维护树；`register_run` 返回 `Busy`/`DepthExceeded`。总并发用 `tokio::sync::Semaphore`。
- **P1-05**：`ToolContext` 的 `scope` 由 core 注入；工具实现放 `crates/core/src/agent_tools.rs`，捕获 `Arc<AgentRuntime>`。**编排工具只对 `profile.orchestrator == true` 注入**（`lead`），避免 coder/explore 也能无限派生。子 run 完成时把结果写进 `completed: HashMap<run_id, ChildResult>` **再**通知等待者；`wait_agent` 先查 completed，没有再 `recv_timeout(60s)`——否则「父先干别的、子先完成」会让 wait 白等 60s。`send_message` 与 `agent.send` 共用同一条路径：`AgentHub` 每 run 一个 `inbox: Mutex<Vec<String>>`，runner 每轮开始前 drain 并追加成 user 消息。子 run 的 checkpoint 独立目录（`<checkpoints>/<父 run>/<子 run>/` 或平级 run id）。P2 迁入阻塞池后，wait 改 async，不再占 worker。
- **P1-07**：只读团队视图先不做操作按钮；数据来自 `agent.list` + 事件；`agent-team-store` 与 `agent-store` 合并（避免两套 run 表）。

### 4.4 P2：并行 + 写安全 + 计划模式（≈13 人日）

> 目标：S3/S4/S5 验收。只读工具并行；写盘不互相覆盖；计划可见、可确认。

| ID | 任务 | 人日 | 车道 | 依赖 | 验收 |
|---|---|---|---|---|---|
| P2-01 | 并发压测 + 执行池（按需） | 1.5 | K | P1-05 | 4 个并行 run 不饿死 async worker；超时/杀树回归；是否池化有压测结论 |
| P2-02 | 只读工具并行（上限 3） | 2.0 | K | P2-01 | 同批多个读工具并发；结果按原顺序回填；单测 |
| P2-03 | 逐文件写锁 + 冲突错误 | 2.0 | K | P2-01 | 两 run 同写：无覆盖、串行、超时 4107；单测 |
| P2-04 | 工具协作式中断 + 取消回归 | 1.0 | K | P1-04 | P1 已能按步停止；本任务补「工具执行中检查中断旗标」并回归；测试 |
| P2-05 | `todo_write` 工具 + `agent.plan` 事件 | 1.5 | K | P1-06 | 计划 3 项 → 事件全量推送 → 落 `plan_json`；单测 |
| P2-06 | 计划面板 | 1.0 | U | P2-05 | 与事件同步、勾选状态；空计划不占位 |
| P2-07 | 审批收件箱倒计时/队列/风险 | 1.0 | U | P0-09 | 多 run 多询问可排序；倒计时；超时说明 |
| P2-08 | 团队视图操作（停止成员 / 看产物 / 重跑） | 2.0 | U | P1-07 | 停成员、看产物、重跑子任务；刷新一致 |
| P2-09 | 文档 + 门禁 + e2e | 1.0 | T | 全部 | S3/S4/S5 手工 + 自动；`verify:ci` |

**关键实现说明**

- **P2-02**：只读工具用 `std::thread::scope` 按 3 个一组并发（**工具是同步的**，`FuturesUnordered` 不适用；不要在方案里假设 async tool），结果按原 index 回填，保证消息顺序与配对。分块并发不需要新增依赖；若后续把 `Tool::call` 改 async，再换 `FuturesUnordered`。
- **P2-01**：池化的前提是把 `Tool` 改成 `Arc<dyn Tool>`、`ToolContext` 拥有化（`Arc<Workspace>` 替代借用），否则 `spawn_blocking` 拿不到 `'static`。先压测 4 并发：若 `block_in_place` 已不饿死 UI 流，可只做「总并发限流」不做池化，把 Arc 改造推到 P4；验收以「4 个并行 run 不饿死 UI 流」为准，不以是否引入池为准。若确认要做池化，P2-01 升为 2.5 并触发一次排期重估。
- **P2-03**：锁放 `fs_ops`（进程级 `OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>>`），`write/create/delete` 进入前加锁；30s 超时回 4107；同 run 内写本来串行，锁主要防跨 run。**范围说明**：插件宿主的 `host/fs.write` 不走 `fs_ops`，仍由插件审批闸门与路径闸门保护；本锁覆盖 Agent 工具与 `workspace.write_file` 等壳侧写路径。
- **P2-04**：`ToolContext` 再增 `cancel: Option<Arc<AtomicBool>>`（P2），`run_command` 轮询它并提前杀树；这是 P1「按步停止」到 P2「工具中停止」的落点。
- **P2-05**：`todo_write` 工具写 run 内存态并持久化到 `agent_run.plan_json`；`agent.plan` 事件全量推送（≤50 项）。**P2-06**：计划面板只读勾选（状态由模型更新）。
- **P2-07**：倒计时需要截止时间，现有 `agent.approval_required` 只有 120s 常量、没有 deadline；本任务给事件增 `deadline_ms`（纯加法，缺省按 120s 算），UI 按它显示剩余时间与超时说明。
- **P2-08**：重跑 = 用同 profile / 同 goal 新建一次 run（不伪造父链；UI 在本地记录「重跑自哪个 run」并展示）。产物从 `artifacts_json` 与检查点读。

### 4.5 P3–P5（epic 级，进入前另出切片方案）

| 阶段 | Epic | 关键交付 | 估算 |
|---|---|---|---|
| **P3** | 技能 + 规则 + hooks | `SKILL.md` 发现/注入/`/skill`；`AGENTS.md` 规则；`pre/post_tool_use` hooks；插件贡献技能 | 10–12 人日 |
| **P4** | 长任务与后台 | `goal` 自动续跑；后台队列 + 启动恢复；定时任务；token/费用预算；worktree 隔离（git 仓库） | 12–14 人日 |
| **P5** | 交付物与生态 | `present` 产物卡片；跨 run 变更集；插件/技能市场元数据 | 9–11 人日 |

> P3–P5 在校准时按 5 / 5 / 4 个工作包估算；进入前必须像 P0–P2 一样拆到「目标 / 改动面 / 依赖 / 验收」粒度。

### 4.6 汇总

| 阶段 | 工作包数 | 人日 | 双人日历（约） | 单人日历（约） |
|---|---|---|---|---|
| P0 | 12 | 23.0 | 3 周 | 4.5 周 |
| P1 | 9 | 15.5 | 2 周 | 3 周 |
| P2 | 9 | 13.0 | 2 周 | 2.5 周 |
| P3 | 5 | 11.0 | 2 周 | 2.5 周 |
| P4 | 5 | 13.0 | 2 周 | 3 周 |
| P5 | 4 | 10.0 | 1 周 | 2 周 |
| **合计** | **44** | **85.5** | **12 周** | **17.5 周** |

> 双人按「K 一人 + U 一人」并行走关键路径；85.5 人日 ÷ 2 ≈ 8.6 周纯工时，阶段依赖、评审与缓冲使日历落到 12 周。含修 bug 与文档，不含休假与外部依赖等待。

---

## 5. 排期

### 5.1 关键路径

```text
P0-02 协议 ─┬─ P0-03 存储 ─ P0-04 上下文 ─ P0-05 Runtime ─ P0-06 事件 ─ P0-07 测试 ─ P0-11 门禁
            └─ P0-08 UI 时间线 ─ P0-09 审批/恢复 ─────────────────────────────┘
P1-01 Profile ─ P1-02 Filter ─ P1-03 运行 ─ P1-04 树 ─ P1-05 编排工具 ─ P1-06 协议 ─ P1-07 团队 UI ─ P1-08 安全
P2-01 执行池 ─ P2-02 并行 ─ P2-03 写锁 ─ P2-04 取消树 ─ P2-05 todo 工具 ─ P2-06 计划面板 ─ P2-07 审批队列 ─ P2-08 团队操作
```

### 5.2 双人甘特（按周）

| 周 | 内核车道（K） | 外壳车道（U） | 文档 / 门禁（T） | 里程碑 |
|---|---|---|---|---|
| W1 | P0-01 / P0-02 / P0-03 | 协议对接、timeline 设计、组件骨架 | P0-01 | 协议冻结 |
| W2 | P0-04 / P0-05 | P0-08 时间线 + 工具卡片 | — | 内核可落库 |
| W3 | P0-06 / P0-07 | P0-09 审批 / 恢复 | P0-10 / P0-11 / P0-12 | **S1 可验收** |
| W4 | P1-01 / P1-02 / P1-03 | 团队静态页（假数据） | — | Profile / 写审批开关可用 |
| W5 | P1-04 / P1-05 / P1-06 | P1-07 团队视图接入 | P1-08 / P1-09 | **S2 可验收** |
| W6 | P2-01 / P2-02 / P2-03 | P2-07 审批队列 | — | 并行地板 / 写锁 |
| W7 | P2-04 / P2-05 | P2-06 计划面板、P2-08 团队操作 | P2-09 | **S3/S4/S5 可验收** |
| W8–W9 | P3：技能发现 / 注入 / 规则 / hooks | 技能选择器 / hook 错误态 | P3 验收 | M9.3 |
| W10–W11 | P4：goal / 后台队列 / 定时 / 预算 / worktree | 长任务面板 / 定时 UI | P4 验收 | M9.4 |
| W12 | P5：present / 变更集 / 市场元数据 | 产物卡 / 变更集视图 | P5 验收 + 回归 | **0.3.0** |

> 单人时按 K→U 串行：P0 4.5 周、P1 3 周、P2 2.5 周（P0–P2 约 10 周）；P3–P5 再 7.5 周，合计约 17.5 周。建议至少 P0–P2 保持双人。

### 5.3 里程碑判定

| 里程碑 | 判定条件 |
|---|---|
| M9.0（P0 末） | S1 通过；`agent_flow` 6 场景；刷新恢复；`verify:ci` 绿 |
| M9.1（P1 末） | S2 通过；explore 越权被 schema 拒绝；运行树可见 |
| M9.2（P2 末） | S3/S4/S5 通过；并行 2 子 Agent；写锁压测无覆盖；计划面板 |
| M9.3（P3 末） | 技能/规则/hook 三件套可用；成本 ≤ 预算 |
| M9.4（P4 末） | 关窗续跑；定时任务产出；预算上限生效 |
| M9.5（P5 末） | 交付物卡片；变更集；0.3.0 打包验收 |

---

## 6. 测试与门禁

### 6.1 测试分层

| 层 | 范围 | 工具 | 频率 |
|---|---|---|---|
| 单元 | profile/filter/事件/上下文/锁/仓储 | `cargo test -p ...` | 每次提交 |
| 集成 | 内核 NDJSON + mock provider | `crates/core/tests/agent_flow.rs` | 每次提交（CI） |
| 契约 | 方法数 / 白名单 / 类型漂移 | `pnpm test methods-contract` + `pnpm types:gen` diff | CI |
| UI 状态 | timeline 映射 / 运行树 / 审批队列 | `vitest`（纯函数 + store） | 每次提交 |
| UI 组件 | 工具卡片 / 团队树 | 暂不引 jsdom；用 Playwright 真 Electron | 每阶段 |
| e2e | 真实模型基线（沿用） | `pnpm e2e:m4` | 阶段末 |
| 迁移 | 0004 库 → 0005 | `#[sqlx::test]` 或临时目录 + `Store::connect` | 每次迁移变更 |

### 6.2 `agent_flow.rs` 场景（P0 起）

1. **单轮文本**：mock 返回纯文本 → `agent.finished.completed`，落库一条 assistant。
2. **多轮历史**：第二轮请求的 messages 含第一轮的 user/assistant/tool（mock 记录请求体断言）。
3. **工具调用**：mock 返回 `read` → 事件 `step → tool_call → tool_result → finished`，顺序与 `seq` 断言。
4. **审批拒绝**：mock 返回 `run_command` → 测试发 `agent.decide(deny)` → 工具错误回灌，运行继续/收尾。
5. **取消**：运行中 `agent.stop` → `finished.cancelled`，无后续事件。
6. **重启恢复**：完成一次运行后杀内核重启 → `agent.list` 有记录；`running` 被标 `interrupted`。
7. **（P1）** explore 越权：mock 让 explore 调 `write` → 请求的 tools 不含 write；若强造 → 4106。
8. **（P1）** spawn/wait：Lead 派 1 子 Agent → 子 run 事件可见 → 父收到摘要。
9. **（P2）** 并行：两个只读子 Agent 同时启动，断言「第二个 started 事件早于第一个 finished 事件」，不比较墙上时间（避免 CI 抖动）。
10. **（P2）** 写锁：两 run 改同一文件 → 无覆盖、无 panic、4107 只在超时出现。

### 6.3 门禁命令

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p ai-ide-core --test agent_flow
pnpm types:gen && git diff --exit-code packages/shared-types/src/generated
pnpm lint && pnpm typecheck && pnpm test
pnpm --filter @ai-ide/desktop build
pnpm verify:ci
```

新增 CI 步骤（本地等价入口同步进 `verify:ci`）：

- `cargo test -p ai-ide-core --test agent_flow`（已在 `cargo test --workspace` 内，但单独列出便于定位）
- `node scripts/check-protocol-docs.mjs`（P0-10 新增：断言文档方法数 = `IMPLEMENTED.len()`）
- `node scripts/e2e-m4.mjs --cases 0 --tasks 2`（可选，检查写审批默认未破坏基线）

### 6.4 非功能验收

| 项 | 目标 | 测法 |
|---|---|---|
| 事件到 UI | P50 < 100ms（本机） | 内核时间戳 vs 渲染时间戳 |
| 会话加载 | 500 条消息 < 300ms | 基准脚本 |
| 落库开销 | 单条消息 < 5ms（WAL） | `cargo bench` 或测试计时 |
| 并行 | 4 个只读 run 不阻塞 UI 流 | 并发 e2e |
| 内存 | 空闲 < 600MB（沿用 NFR） | 任务管理器/进程计数 |
| 安全 | explore 无写工具；事件无明文 key | 单测 + `scan:secrets` |

---

## 7. 风险与应对

| # | 风险 | 触发信号 | 应对 |
|---|---|---|---|
| 1 | 时间线重构拖垮 UI | `ai-store` 测试大面积改 | 保留 `bubbles` 兼容层一个阶段；timeline 纯函数先行，组件后接 |
| 2 | 写审批默认值引发体验反弹 | 用户频繁点「允许」/关掉功能 | 按工作区「自动接受」开关；审批卡支持「本目录始终允许」；首启引导 |
| 3 | 同步工具拖死并行 | 并行 run 卡住、CPU 空转 | P0 `block_in_place`；P2 执行池；压测 4 并发 |
| 4 | 并发写盘覆盖 | 两 run 同文件、回滚互相覆盖 | P1 写锁；P2 同 run 串行；回滚按 run 归属并提示冲突 |
| 5 | 事件风暴/顺序错乱 | UI 卡顿、卡片错位 | `seq` + 去重；文本批量；单 run 事件限速 |
| 6 | 历史超预算 | 长会话 4004/4108 | 窗口 + 摘要；子 Agent 默认无历史；提示「新开会话」 |
| 7 | 小模型不会用编排工具 | 不 spawn / 乱 spawn | `lead` 用强模型；工具描述写「何时用/何时不用」；Team 模式显式开启 |
| 8 | 迁移损坏旧库 | 启动失败 | 迁移前自动备份；迁移后自检表/列；失败回滚到备份并提示 |
| 9 | 协议漂移 | 文档/常量/白名单不一致 | 4 处同步 + 文档断言脚本；CI 拦 |
| 10 | 测试脚手架成本超预期 | P0-07 拖期 | mock provider 先支持两种响应；场景按优先级减到 4 条 |

---

## 8. 发布与回滚

- **版本**：协议 1.1（minor）；应用 0.2.0-alpha → 0.2.0；P2 后 0.3.0。
- **兼容**：新增字段全部 `serde(default)`；`AgentRunStatus::Interrupted` 是新枚举值，旧 UI 遇到未知值需降级（TS 侧用字符串联合 + `default` 分支）。
- **迁移**：纯加法；`sqlx` 不支持 down migration，回滚靠「备份 + 代码回退」。迁移前自动备份 `sessions.db`。
- **特性开关**：设置项 `agent.team.enabled`（默认开，P1 起）；关闭时隐藏 Team 模式与编排工具，其余功能不受影响。
- **回滚演练**：P0-12 与每个里程碑各做一次「回退到上一版 + 用备份库启动」的演练。

---

## 9. 需要用户拍板

| # | 问题 | 选项 | 建议 | 影响 |
|---|---|---|---|---|
| 1 | 写盘默认 | A. 默认审批 + 自动接受开关 B. 维持自动放行 | **A** | 体验 vs 安全；e2e 需改 |
| 2 | 并发默认 | 总 8 / 子 4 / 深度 2；或更保守 4/2/2 | **8/4/2**（设置可调） | 资源与模型成本 |
| 3 | 子 Agent 模型 | A. 继承会话模型 B. explore/plan 用轻量模型 | **A 起步**，B 作为可选配置 | 成本与质量 |
| 4 | 旧 AgentPanel | A. P0 直接移除 B. 保留「高级」折叠 | **B 保留一个版本** | 迁移平滑度 |
| 5 | 组件测试 | A. P0 引 jsdom + RTL B. 纯函数 + Playwright | **B** | 初期速度 |
| 6 | 技能格式 | A. 兼容 `SKILL.md` B. 自研 | **A** | 生态迁移 |
| 7 | worktree | A. P4 做 B. 只做文件锁 | **A（git 仓库）**，非 git 项目降级为锁 | 并行写隔离强度 |

> 未拍板项按「建议」执行；第 1 项建议在 P0-01 前确认，因为它决定 P0-11 的 e2e 改法。
> **2026-12-01 开工拍板**：第 1 项取 A（默认审批 + 工作区「自动接受编辑」开关），第 2 项取 8/4/2，第 4 项取 B（旧 AgentPanel 保留一个版本）；其余按建议执行。拍板记录随 P0-01 一并落库。

---

## 附录 A · 文件改动清单（按阶段）

**P0 新增**

- `crates/agent/src/event.rs`
- `crates/core/src/agent_runtime.rs`
- `crates/core/src/agent_events.rs`
- `crates/store/src/repo/agent.rs`
- `crates/store/migrations/0005_agent_run.sql`
- `crates/core/tests/agent_flow.rs`
- `crates/core/tests/common/mock_provider.rs`
- `apps/desktop/src/renderer/src/timeline.ts`
- `apps/desktop/src/renderer/src/components/ToolCallCard.tsx`
- `scripts/check-protocol-docs.mjs`

**P0 修改**

- `crates/protocol/src/{methods,dto,error,version}.rs`
- `crates/core/src/{agent_api,dispatch,state,context,lib}.rs`
- `crates/core/src/{session_api,session_export,checkpoint_api}.rs`（`MessageView` / `CheckpointView` 字面量补字段）
- `crates/agent/src/{runner,registry,error,message,lib}.rs`
- `crates/store/src/{store.rs,model.rs,repo/mod.rs,repo/message.rs,repo/session.rs}`
- `crates/store/tests/persistence.rs`（迁移数 4 → 5）
- `packages/shared-types/src/index.ts`、`src/generated/*`（ts-rs）
- `apps/desktop/src/renderer/src/{ai-store,agent-store,session-store,agent-api}.ts`
- `apps/desktop/src/renderer/src/components/{ChatPanel,AgentPanel,ApprovalOverlay}.tsx`
- `apps/desktop/src/renderer/src/{App.tsx,styles.css}`
- `apps/desktop/src/main/policy.ts`、`apps/desktop/src/shared/methods-contract.test.ts`
- `package.json`、`.github/workflows/ci.yml`（挂 `check-protocol-docs`）
- `README.md`、`docs/00-README.md`、`docs/03`、`docs/04`、`docs/25`

**P1 新增**：`crates/agent/src/profile.rs`、`crates/core/src/agent_tools.rs`、`crates/store/src/repo/settings.rs`、`apps/desktop/src/renderer/src/agent-team-store.ts`、`components/{AgentTeamPanel,RunDetail}.tsx`。
**P1 修改**：`crates/agent/src/{registry,runner}.rs`、`crates/core/src/{agent_api,dispatch,state}.rs`、协议三件套、`ai-store`、`agent-api.ts`、`App.tsx`、`ActivityBar.tsx`、`store.ts`、`policy.ts`。
**P2 新增**：`components/PlanPanel.tsx`；**修改**：`crates/core/src/agent_tools.rs`（todo 工具）、`crates/agent/src/runner.rs`（并行）、`crates/workspace/src/fs_ops.rs`（锁）、`crates/core/src/agent_api.rs`（stop 树）、`policy.ts`。

## 附录 B · 任务索引（P0–P2，供看板导入）

```csv
id,phase,lane,title,pd,deps
M9-P0-01,P0,T,决策冻结与分支,0.5,
M9-P0-02,P0,K,协议增量,2.0,M9-P0-01
M9-P0-03,P0,K,迁移0005与仓储,2.5,M9-P0-02
M9-P0-04,P0,K,上下文组装v2,2.0,M9-P0-03
M9-P0-05,P0,K,Runtime抽取与落库,3.0,M9-P0-03;M9-P0-04
M9-P0-06,P0,K,事件面,2.5,M9-P0-05
M9-P0-07,P0,K/T,测试脚手架与agent_flow,2.5,M9-P0-06
M9-P0-08,P0,U,时间线与工具卡片,3.5,M9-P0-02
M9-P0-09,P0,U,审批收件箱与恢复,2.5,M9-P0-08;M9-P0-05
M9-P0-10,P0,T,文档回写,0.5,M9-P0-06
M9-P0-11,P0,K/T,门禁与e2e迁移,1.0,M9-P0-07;M9-P0-09;M9-P0-10
M9-P0-12,P0,T,发布0.2.0-alpha.1,0.5,M9-P0-11
M9-P1-01,P1,K,Profile注册表,2.0,M9-P0-05
M9-P1-02,P1,K,ToolFilter与裁剪,1.5,M9-P1-01
M9-P1-03,P1,K,profile感知运行与写审批开关,2.0,M9-P1-01;M9-P1-02
M9-P1-04,P1,K,运行树与并发闸门,2.0,M9-P0-05
M9-P1-05,P1,K,编排工具,3.0,M9-P1-03;M9-P1-04;M9-P0-06
M9-P1-06,P1,K,agent.get/send协议,1.0,M9-P1-05
M9-P1-07,P1,U,团队视图,2.0,M9-P1-06
M9-P1-08,P1,K/T,只读强制与安全用例,1.0,M9-P1-02;M9-P1-05
M9-P1-09,P1,T,文档与门禁,1.0,M9-P1-07;M9-P1-08
M9-P2-01,P2,K,并发压测与执行池,1.5,M9-P1-05
M9-P2-02,P2,K,只读工具并行,2.0,M9-P2-01
M9-P2-03,P2,K,逐文件写锁,2.0,M9-P2-01
M9-P2-04,P2,K,取消树与协作式中断,1.0,M9-P1-04
M9-P2-05,P2,K,todo与计划事件,1.5,M9-P1-06
M9-P2-06,P2,U,计划面板,1.0,M9-P2-05
M9-P2-07,P2,U,审批队列与倒计时,1.0,M9-P0-09
M9-P2-08,P2,U,团队操作,2.0,M9-P1-07
M9-P2-09,P2,T,文档与门禁,1.0,M9-P2-02;M9-P2-03;M9-P2-06;M9-P2-07;M9-P2-08
```

## 附录 C · 参考

- [25-多Agent与对话式开发差距分析.md](./25-多Agent与对话式开发差距分析.md)
- [03-内核接口协议规范.md](./03-内核接口协议规范.md)（方法/事件/错误码的现有口径）
- [04-AI能力与Agent设计.md](./04-AI能力与Agent设计.md)（循环、工具、权限、检查点）
- [14-插件系统设计.md](./14-插件系统设计.md)（宿主 API，P3 技能贡献的落点）
- [24-插件UI贡献点设计.md](./24-插件UI贡献点设计.md)（声明式视图，可复用于只读看板原型）
- DSH `docs/subsystems/{subagent,workflow,skills}.zh.md`、Claude Code 官方 sub-agents / agent-teams / hooks / checkpointing、WorkBuddy 专家团与安全中心（链接见 25 附录 B）
