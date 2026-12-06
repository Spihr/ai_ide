/**
 * 跨 run 变更集导出（P5-02）。
 *
 * 纯函数：输入 `GitChangesetResult`，输出 Markdown/CSV 文本。下载动作留给 UI，
 * 这样格式可以单测，不依赖 DOM。
 */

import type { GitChangesetResult } from '@ai-ide/shared-types'

function csvCell(value: string | number): string {
  const text = String(value)
  if (/[",\n]/.test(text)) return `"${text.replaceAll('"', '""')}"`
  return text
}

/** 按 run 展开的 CSV：run 分支 + 文件 + 增删。 */
export function changesetToCsv(changeset: GitChangesetResult): string {
  const rows = ['run_branch,path,additions,deletions']
  for (const run of changeset.runs) {
    for (const file of run.files) {
      rows.push(
        [csvCell(run.branch), csvCell(file.path), file.additions, file.deletions].join(',')
      )
    }
  }
  return `${rows.join('\n')}\n`
}

/** Markdown：总览 + 每个 run 的文件表。 */
export function changesetToMarkdown(changeset: GitChangesetResult): string {
  const lines: string[] = [
    '# 跨 run 变更集',
    '',
    `- 分支：${changeset.branches.join('、') || '（无）'}`,
    `- 文件：${changeset.files.length}`,
    `- 总增删：+${changeset.total_additions} / -${changeset.total_deletions}`,
    '',
    '## 汇总',
    '',
    '| 文件 | + | - | 分支数 |',
    '| --- | ---: | ---: | ---: |'
  ]
  for (const file of changeset.files) {
    lines.push(`| ${file.path} | ${file.additions} | ${file.deletions} | ${file.branches.length} |`)
  }
  lines.push('', '## 按 run', '')
  for (const run of changeset.runs) {
    lines.push(
      `### ${run.branch}`,
      '',
      `+${run.total_additions} / -${run.total_deletions}`,
      '',
      '| 文件 | + | - |',
      '| --- | ---: | ---: |'
    )
    for (const file of run.files) {
      lines.push(`| ${file.path} | ${file.additions} | ${file.deletions} |`)
    }
    lines.push('')
  }
  return lines.join('\n')
}
