//! 后台任务队列（P4-02）。
//!
//! 首版只承载「目标续跑」这一种 job：运行收尾时把合成 `agent.start` 投进来，由
//! 独立 worker 重走标准启动路径。队列在内存里，进程重启后的目标由
//! `agent_api::recover_goals` 扫描 `goal.launch_json` 补投。
//!
//! 把队列从 `dispatch` 抽出来，是为了后续定时任务 / 预算检查可以复用同一套
//! worker 与排队计数，而不是再长一条私有 channel。

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use ai_ide_protocol::Request;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use crate::agent_api;
use crate::peer::Peer;
use crate::state::AppState;

enum Job {
    AgentStart {
        peer: Arc<Peer>,
        state: Arc<AppState>,
        req: Request,
    },
}

static QUEUE: OnceLock<UnboundedSender<Job>> = OnceLock::new();
static QUEUED: AtomicUsize = AtomicUsize::new(0);
static RUNNING: AtomicUsize = AtomicUsize::new(0);

fn sender() -> &'static UnboundedSender<Job> {
    QUEUE.get_or_init(|| {
        let (sender, mut receiver) = unbounded_channel::<Job>();
        tokio::spawn(async move {
            while let Some(job) = receiver.recv().await {
                QUEUED.fetch_sub(1, Ordering::Relaxed);
                RUNNING.fetch_add(1, Ordering::Relaxed);
                match job {
                    Job::AgentStart { peer, state, req } => {
                        agent_api::start(&peer, state, &req).await;
                    }
                }
                RUNNING.fetch_sub(1, Ordering::Relaxed);
            }
        });
        sender
    })
}

/// 投一条「按已有参数再启动一次 Agent」的后台任务。
pub fn enqueue_agent_start(peer: Arc<Peer>, state: Arc<AppState>, req: Request) {
    QUEUED.fetch_add(1, Ordering::Relaxed);
    if sender().send(Job::AgentStart { peer, state, req }).is_err() {
        QUEUED.fetch_sub(1, Ordering::Relaxed);
    }
}

/// `background.stats`：只读队列计数。
pub async fn stats_api(peer: &Peer, req: &Request) {
    let (queued, running) = stats();
    peer.respond(
        &req.id,
        &ai_ide_protocol::dto::BackgroundStats {
            queued: queued as u64,
            running: running as u64,
        },
    )
    .await;
}

/// `(排队数, 正在执行数)`；用于诊断与 `background.stats`。
pub fn stats() -> (usize, usize) {
    (
        QUEUED.load(Ordering::Relaxed),
        RUNNING.load(Ordering::Relaxed),
    )
}
