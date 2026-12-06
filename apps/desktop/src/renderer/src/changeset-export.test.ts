import { describe, expect, it } from 'vitest'

import type { GitChangesetResult } from '@ai-ide/shared-types'

import { changesetToCsv, changesetToMarkdown } from './changeset-export'

const sample: GitChangesetResult = {
  branches: ['aiide/run-a', 'aiide/run-b'],
  files: [
    {
      path: 'src/a.ts',
      additions: 3,
      deletions: 1,
      branches: ['aiide/run-a', 'aiide/run-b']
    }
  ],
  runs: [
    {
      branch: 'aiide/run-a',
      files: [{ path: 'src/a.ts', additions: 3, deletions: 1, branches: ['aiide/run-a'] }],
      total_additions: 3,
      total_deletions: 1
    },
    {
      branch: 'aiide/run-b',
      files: [{ path: '说明,文件.md', additions: 1, deletions: 0, branches: ['aiide/run-b'] }],
      total_additions: 1,
      total_deletions: 0
    }
  ],
  total_additions: 4,
  total_deletions: 1
}

describe('changeset export', () => {
  it('writes CSV rows per run and escapes commas', () => {
    const csv = changesetToCsv(sample)
    expect(csv.split('\n')[0]).toBe('run_branch,path,additions,deletions')
    expect(csv).toContain('aiide/run-a,src/a.ts,3,1')
    expect(csv).toContain('"说明,文件.md"')
  })

  it('writes Markdown summary and per-run tables', () => {
    const markdown = changesetToMarkdown(sample)
    expect(markdown).toContain('# 跨 run 变更集')
    expect(markdown).toContain('| src/a.ts | 3 | 1 | 2 |')
    expect(markdown).toContain('### aiide/run-b')
    expect(markdown).toContain('说明,文件.md')
  })
})
