/**
 * 后台队列统计（P4-02）：只读。
 */

import { Methods, type BackgroundStats } from '@ai-ide/shared-types'

export const backgroundApi = {
  stats: (): Promise<BackgroundStats> =>
    window.aiide.request(Methods.background.stats, {}) as Promise<BackgroundStats>
}
