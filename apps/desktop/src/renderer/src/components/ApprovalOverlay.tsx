/**
 * 常驻审批浮层：任何视图下都要能看见的裁决入口。
 *
 * 之前这里只渲染 `plugin-host` 那一条通道；M9 P0 起接管**全部**待裁决询问
 * （Agent 运行与插件宿主）。理由不变：`AgentPanel` 只在 AI 侧栏可见，
 * 长任务跑到一半切去看 Git 时，那条询问会一直等到 120s 超时判拒。
 *
 * 与 `AgentPanel` 的分工从「互斥切分」改成「浮层唯一入口」：面板里不再内联
 * 审批卡，避免同一件事出现两张卡、用户裁决两次。
 */

import { decideApproval, useAgent } from '../agent-store'
import { ApprovalCard } from './ApprovalCard'

export function ApprovalOverlay(): React.JSX.Element | null {
  const agent = useAgent()
  // 先到期的排前面：多条询问同时挂起时，用户先处理最快超时的那条。
  // `deadlineMs = 0` 表示内核没给截止时间，排到末尾而不是「1970 年」。
  const deadlineOf = (value: number): number =>
    value > 0 ? value : Number.MAX_SAFE_INTEGER
  const approvals = [...agent.approvals].sort(
    (left, right) => deadlineOf(left.deadlineMs) - deadlineOf(right.deadlineMs)
  )

  // 没有待裁决就整块不渲染：空壳浮层会挡住编辑器，也会把点击吞掉。
  if (approvals.length === 0) return null

  return (
    <div className="approval-overlay" data-testid="approval-overlay">
      <div
        className="approval-overlay__panel"
        role="dialog"
        aria-modal="true"
        aria-label="操作审批"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <div className="approval-overlay__head">
          <span>有操作要动你的东西，等你点头</span>
          <span className="approval-overlay__count" data-testid="approval-overlay-count">
            待裁决 {approvals.length} 项
          </span>
        </div>
        {/* 超时即拒：不理它不会让操作偷偷跑掉，只会让本次调用失败。 */}
        <p className="approval-overlay__hint">
          这些询问来自正在运行的 Agent 或插件宿主。不理它会按拒绝处理（约 120 秒后超时，
          对应操作不会执行）。
        </p>
        {approvals.map((approval) => (
          <ApprovalCard
            key={approval.approvalId}
            approval={approval}
            onDecide={(decision, reason) => {
              void decideApproval(approval.approvalId, decision, reason)
            }}
          />
        ))}
      </div>
    </div>
  )
}
