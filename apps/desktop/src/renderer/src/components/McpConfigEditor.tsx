/**
 * MCP 配置编辑区（M7 切片三）：把 `mcp.json` 的一条 Server 用表单改出来。
 *
 * 与 `McpPanel` 的分工：那个面板只「看和用」（清单、连接、试跑），这块只「改」。
 * 分开放的另一个原因是失败模式不同——面板的错是「连不上」，这里的错是「文件写坏
 * 了」，两者该显示在不同的位置。
 *
 * 三处刻意的约束：
 *
 * 1. **编辑已存在的条目时 `name` 只读**。改名在内核看来是「新增一条 + 旧条目还在」，
 *    会静默多出一个 Server；真要改名，删掉再建，用户在两步里都能看见。
 * 2. **删除要行内二次确认**。它和保存不同：保存是「我在写我想写的东西」，删除是
 *    「把一段可能写得很辛苦的配置抹掉」，而且连带断开活连接、下架工具。
 * 3. **`raw_text` 只读展示**。坏文件（`valid = false`）时它就是唯一能看的东西，
 *    给人复制出去用编辑器修，而不是在面板里猜哪里坏了。
 */

import { useEffect, useState } from 'react'

import {
  deleteMcpServer,
  loadMcpConfig,
  saveMcpServer,
  useMcp
} from '../mcp-store'
import {
  emptyServerForm,
  formOfServer,
  isStdioTransport,
  MCP_TRANSPORTS,
  type McpServerForm,
  summarizeServer
} from '../mcp-config-form'

interface EditingState {
  form: McpServerForm
  /** `true`：覆盖已有条目；`false`：新增（同名时内核会拒写，不会顶掉旧的）。 */
  replace: boolean
}

export function McpConfigEditor(): React.JSX.Element {
  const state = useMcp()
  const [editing, setEditing] = useState<EditingState | null>(null)
  /** 待确认删除的 Server 名。 */
  const [confirmingRemove, setConfirmingRemove] = useState<string | null>(null)
  const [showRaw, setShowRaw] = useState(false)

  // 配置原文只在打开这块时取一次；面板顶部那个「刷新」管的是清单，不是文件。
  useEffect(() => {
    void loadMcpConfig()
  }, [])

  const config = state.config
  const form = editing === null ? null : editing.form
  const stdio = form !== null && isStdioTransport(form.transport)

  function patchForm(patch: Partial<McpServerForm>): void {
    setEditing((current) =>
      current === null ? current : { form: { ...current.form, ...patch }, replace: current.replace }
    )
  }

  function startCreate(transport: string): void {
    setConfirmingRemove(null)
    setEditing({ form: emptyServerForm(transport), replace: false })
  }

  function startEdit(server: { name: string }): void {
    const draft = config?.servers.find((item) => item.name === server.name)
    if (draft === undefined) return
    setConfirmingRemove(null)
    setEditing({ form: formOfServer(draft), replace: true })
  }

  async function onSave(): Promise<void> {
    if (form === null || editing === null) return
    if (await saveMcpServer(form, editing.replace)) setEditing(null)
  }

  async function onRemove(name: string): Promise<void> {
    setConfirmingRemove(null)
    if (editing !== null && editing.replace && editing.form.name === name) setEditing(null)
    await deleteMcpServer(name)
  }

  return (
    <div data-testid="mcp-config">
      <h3 className="ai-section__title">配置（mcp.json）</h3>
      <div className="ai-note">
        这里改的就是内核读的那份 <code>mcp.json</code>
        {config !== null ? (
          <>
            ：<code>{config.path}</code>
          </>
        ) : null}
        。写盘前会整份校验，装不上的配置直接拒写；<code>{'${ENV}'}</code> 原样保留，不会被展开成明文。
      </div>

      {config === null ? (
        <p className="panel__hint">{state.configLoading ? '正在读取配置…' : '还没读到配置。'}</p>
      ) : (
        <>
          {!config.valid ? (
            <div className="ai-result ai-result--bad" data-testid="mcp-config-invalid">
              {config.error ?? '配置文件解析失败。'}
              <div className="ai-note__warn">
                文件坏了就不自动重写（重写等于把用户手写的内容整份丢掉）：请展开下面的原文，
                手工修好后再回来。
              </div>
            </div>
          ) : null}

          {config.servers.length === 0 ? (
            <p className="panel__hint">
              {config.exists ? '文件里还没有任何 Server。' : '这个文件还不存在，保存第一条时内核会建出来。'}
            </p>
          ) : (
            <div className="ai-list" data-testid="mcp-config-servers">
              {config.servers.map((server) => {
                const waiting = confirmingRemove === server.name
                return (
                  <div className="ai-list__item" key={server.name} data-testid={`mcp-config-row-${server.name}`}>
                    <div className="mcp-server__head">
                      <span className="mcp-server__name">{server.name}</span>
                      {server.disabled ? <span className="mcp-server__state">已停用</span> : null}
                    </div>
                    <div className="ai-list__meta">{summarizeServer(server)}</div>
                    <div className="ai-row">
                      <button
                        className="ai-button ai-button--tiny"
                        type="button"
                        data-testid={`mcp-config-edit-${server.name}`}
                        disabled={state.configSaving}
                        onClick={() => startEdit(server)}
                      >
                        编辑
                      </button>
                      <button
                        className="ai-button ai-button--tiny ai-button--danger"
                        type="button"
                        data-testid={`mcp-config-remove-${server.name}`}
                        disabled={state.configSaving}
                        onClick={() =>
                          waiting ? void onRemove(server.name) : setConfirmingRemove(server.name)
                        }
                      >
                        {waiting ? '确认删除' : '删除'}
                      </button>
                      {waiting ? (
                        <button
                          className="ai-button ai-button--tiny"
                          type="button"
                          onClick={() => setConfirmingRemove(null)}
                        >
                          取消
                        </button>
                      ) : null}
                    </div>
                  </div>
                )
              })}
            </div>
          )}

          <div className="ai-row">
            <button
              className="ai-button ai-button--tiny"
              type="button"
              data-testid="mcp-config-add-stdio"
              disabled={state.configSaving}
              onClick={() => startCreate('stdio')}
            >
              新增 stdio
            </button>
            <button
              className="ai-button ai-button--tiny"
              type="button"
              data-testid="mcp-config-add-http"
              disabled={state.configSaving}
              onClick={() => startCreate('http')}
            >
              新增 HTTP
            </button>
            <button
              className="ai-button ai-button--tiny"
              type="button"
              data-testid="mcp-config-reload"
              disabled={state.configLoading}
              onClick={() => void loadMcpConfig()}
            >
              重新读取
            </button>
            <button
              className="ai-button ai-button--tiny"
              type="button"
              onClick={() => setShowRaw((current) => !current)}
            >
              {showRaw ? '收起原文' : '看原文'}
            </button>
          </div>

          {showRaw ? (
            <pre className="mcp-pre" data-testid="mcp-config-raw">
              {config.raw_text}
            </pre>
          ) : null}
        </>
      )}

      {form !== null && editing !== null ? (
        <div className="mcp-config-form" data-testid="mcp-config-form">
          <h3 className="ai-section__title">
            {editing.replace ? `编辑：${editing.form.name}` : '新增 Server'}
          </h3>
          {editing.replace ? (
            <div className="ai-note">
              条目名不可改：改名在内核看来是「多一条新 Server」，旧的还在。要换名，删掉再建。
            </div>
          ) : null}

          <label className="ai-field">
            <span>名称（mcp.json 里的 key）</span>
            <input
              className="ai-input"
              data-testid="mcp-config-name"
              disabled={editing.replace}
              value={form.name}
              onChange={(event) => patchForm({ name: event.target.value })}
            />
          </label>

          <label className="ai-field">
            <span>transport</span>
            <select
              className="ai-input"
              data-testid="mcp-config-transport"
              value={form.transport}
              onChange={(event) => patchForm({ transport: event.target.value })}
            >
              <option value="">（不写 type，由内核推断）</option>
              {MCP_TRANSPORTS.map((item) => (
                <option key={item} value={item}>
                  {item}
                </option>
              ))}
            </select>
          </label>

          {stdio ? (
            <>
              <label className="ai-field">
                <span>command</span>
                <input
                  className="ai-input"
                  data-testid="mcp-config-command"
                  value={form.command}
                  onChange={(event) => patchForm({ command: event.target.value })}
                />
              </label>
              <div className="ai-note">
                Windows 上跑 <code>npx</code> 要写成 <code>cmd</code> + 参数 <code>/C</code>、
                <code>npx</code>、<code>--yes</code>、包名：<code>npx.cmd</code> 不是可执行体，
                内核直接启会找不到文件。
              </div>
              <label className="ai-field">
                <span>args（一行一个）</span>
                <textarea
                  className="ai-textarea"
                  spellCheck={false}
                  rows={4}
                  data-testid="mcp-config-args"
                  value={form.argsText}
                  onChange={(event) => patchForm({ argsText: event.target.value })}
                />
              </label>
              <label className="ai-field">
                <span>env（一行一个 KEY=VALUE，值可写 {'${ENV}'}）</span>
                <textarea
                  className="ai-textarea"
                  spellCheck={false}
                  rows={3}
                  data-testid="mcp-config-env"
                  value={form.envText}
                  onChange={(event) => patchForm({ envText: event.target.value })}
                />
              </label>
              <label className="ai-field">
                <span>cwd（可空）</span>
                <input
                  className="ai-input"
                  data-testid="mcp-config-cwd"
                  value={form.cwd}
                  onChange={(event) => patchForm({ cwd: event.target.value })}
                />
              </label>
            </>
          ) : (
            <>
              <label className="ai-field">
                <span>url</span>
                <input
                  className="ai-input"
                  data-testid="mcp-config-url"
                  value={form.url}
                  onChange={(event) => patchForm({ url: event.target.value })}
                />
              </label>
              <label className="ai-field">
                <span>headers（一行一个 KEY=VALUE，值可写 {'${ENV}'}）</span>
                <textarea
                  className="ai-textarea"
                  spellCheck={false}
                  rows={3}
                  data-testid="mcp-config-headers"
                  value={form.headersText}
                  onChange={(event) => patchForm({ headersText: event.target.value })}
                />
              </label>
            </>
          )}

          <label className="ai-field">
            <span>启用</span>
            <div className="ai-row">
              <input
                type="checkbox"
                data-testid="mcp-config-enabled"
                checked={!form.disabled}
                onChange={(event) => patchForm({ disabled: !event.target.checked })}
              />
              <span className="ai-list__meta">
                取消勾选会把 <code>"disabled": true</code> 写进文件：条目留着，内核装载时跳过。
              </span>
            </div>
          </label>

          <div className="ai-row">
            <button
              className="ai-button ai-button--primary"
              type="button"
              data-testid="mcp-config-save"
              disabled={state.configSaving}
              onClick={() => void onSave()}
            >
              {state.configSaving ? '写入中…' : editing.replace ? '保存（覆盖）' : '保存'}
            </button>
            <button
              className="ai-button ai-button--tiny"
              type="button"
              onClick={() => setEditing(null)}
            >
              放弃
            </button>
          </div>
        </div>
      ) : null}
    </div>
  )
}
