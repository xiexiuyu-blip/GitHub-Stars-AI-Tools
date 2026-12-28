//! 旧任务与远端向量保留原账本。设备上的按需请求与主动探测按唯一请求号预留和结算。
mod job_usage;
pub(crate) mod ledger;
pub(crate) mod legacy_receipts;
pub(crate) mod policy;
pub(crate) mod review;
#[cfg(test)]
mod scope_tests;

use crate::{jobs, storage::DatabaseGeneration, AppStorage};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 旧功能没有给输出设 `max_tokens`，输出长度不可控；按一个宽松的值估：至少 3000，翻译这类输出和输入一样长的取输入的长度。
/// 一篇 README 摘要实测输出约 1k，标签网络一批可达几千。
const MIN_OUTPUT_ALLOWANCE_TOKENS: u64 = 3_000;

/// 单次调用记进账本的上限（每一列）。服务商回一个离谱的用量（几十亿）会让账本求和溢出，
/// 「最近 24 小时已用」读不出来，队列和旧功能都被锁 24 小时。
const MAX_RECORDED_TOKENS: u64 = 5_000_000;

/// 一次调用的真实用量超过这个数就不信（比最大的模型上下文窗口还大）：
/// 一个离谱的 `usage` 会把当天额度整个占满，改按文字估。
pub(crate) const MAX_PLAUSIBLE_CALL_TOKENS: u64 = 300_000;

/// 拒绝时的前缀。调用方用 `is_refusal` 认它。
pub const REFUSAL_PREFIX: &str = "AI 额度：";

/// 旧功能在账本里的标记（`ai_jobs.prompt_version`）。
const LEGACY_TAG: &str = "legacy";
/// 远程向量按输入用量在同一本账里结算。
pub(crate) const EMBEDDING_TAG: &str = "embedding";
/// 043 历史精选和 044 请求使用同一用途名；历史金额在总账中只算一次。
pub const SOLVE_RERANK_TAG: &str = "solve-rerank";
/// 精选同时受按需额度的一半和这个固定上限约束。
pub const SOLVE_RERANK_DAILY_TOKENS: u64 = 300_000;

static DATABASE: OnceLock<(PathBuf, DatabaseGeneration)> = OnceLock::new();

/// 这个线程当前这次请求在账本里的预留行。
#[derive(Clone)]
struct Reservation {
    database: PathBuf,
    generation: DatabaseGeneration,
    id: String,
    /// 提示词那部分的估计用量：请求没有记账就结束时，只留这么多。
    input_estimate: u64,
    /// 预留的总量（提示词 + 输出余量）。流式回复没有真实用量时，记账不能比它还少。
    reserved_total: u64,
    /// 唯一请求归属，不能在迟到回执中重新推断。
    tag: &'static str,
}

thread_local! {
    static PROBE_DEPTH: Cell<u32> = const { Cell::new(0) };
    static RERANK_DEPTH: Cell<u32> = const { Cell::new(0) };
    static PERMIT_DEPTH: Cell<u32> = const { Cell::new(0) };
    static RESERVATION: RefCell<Option<Reservation>> = const { RefCell::new(None) };
    /// 最近这次尝试可能已经到了服务商那里（流式请求收到了状态行、读到一半断了），还没记进 `EXTRA_TOKENS`。
    static MAYBE_BILLED: Cell<bool> = const { Cell::new(false) };
    /// 同一次请求里更早的、已经失败但可能计费的尝试（5xx 后重试、流式失败后回退到普通请求）：
    /// 每次按提示词的估计用量记一笔，最后结算（或收尾）时一起算进去。
    static EXTRA_TOKENS: Cell<u64> = const { Cell::new(0) };
}

#[cfg(test)]
thread_local! {
    /// 测试里指定这个线程用哪个库（见 `testing::Dir::use_in_this_thread`）；正式运行里没有这一项。
    static TEST_DATABASE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// 安装启动时已验证的库世代。路径可能被复用，不是结算凭据。
pub(crate) fn install(storage: &AppStorage) -> Result<(), String> {
    let _active = storage.generation().enter()?;
    let installed = DATABASE.get_or_init(|| {
        (
            storage.database_path().to_owned(),
            storage.generation().clone(),
        )
    });
    if installed.0 != storage.database_path() {
        return Err(policy::UNCERTAIN.into());
    }
    installed.1.enter().map(|_| ())
}

fn generation_for_request(path: &Path) -> Result<DatabaseGeneration, String> {
    #[cfg(test)]
    if DATABASE.get().is_none() {
        // 无宿主的合成库：只在首次申请许可时绑定，绝不在回包时重新 capture。
        return DatabaseGeneration::capture(path);
    }
    DATABASE
        .get()
        .filter(|(p, _)| p == path)
        .map(|(_, g)| g.clone())
        .ok_or_else(|| policy::UNCERTAIN.to_owned())
}

fn database_in_use() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(path) = TEST_DATABASE.with(|slot| slot.borrow().clone()) {
        return Some(path);
    }
    DATABASE.get().map(|(path, _)| path.clone())
}

pub fn is_refusal(message: &str) -> bool {
    message.starts_with(REFUSAL_PREFIX)
}

struct ProbeScope;

impl Drop for ProbeScope {
    fn drop(&mut self) {
        PROBE_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// 仅既有主动探测可越过普通后台暂停；全局停付与设备控制文件校验仍然生效。
pub fn probe<R>(run: impl FnOnce() -> R) -> R {
    PROBE_DEPTH.with(|depth| depth.set(depth.get() + 1));
    let _scope = ProbeScope;
    run()
}

fn probing() -> bool {
    PROBE_DEPTH.with(|depth| depth.get() > 0)
}

struct RerankScope;

impl Drop for RerankScope {
    fn drop(&mut self) {
        RERANK_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
    }
}

/// 同步模型调用使用设备级按需额度，批次、单张和后台预算均不授权精选。
pub fn solve_rerank<R>(run: impl FnOnce() -> R) -> R {
    RERANK_DEPTH.with(|depth| depth.set(depth.get() + 1));
    let _scope = RerankScope;
    run()
}

fn reranking() -> bool {
    RERANK_DEPTH.with(|depth| depth.get() > 0)
}

/// 预留 / 记账用哪套规矩。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Policy {
    Legacy,
    Probe,
    Embedding,
    SolveRerank,
    Demand(Demand, u32),
}

impl Policy {
    fn tag(self) -> &'static str {
        match self {
            Policy::Legacy => LEGACY_TAG,
            Policy::Probe => "probe",
            Policy::Embedding => EMBEDDING_TAG,
            Policy::SolveRerank => SOLVE_RERANK_TAG,
            Policy::Demand(Demand::Read, _) => "read",
            Policy::Demand(Demand::Search, _) => "search",
        }
    }
}

/// 通过了额度检查的凭证，拿着它直到请求结束并记完账。同一个线程里可以嵌套
/// （流式请求失败后会在里面再发一次普通请求）：只有最外层真的在账本里预留，也只有它在结束时收尾。
///
/// 它不能跨线程（`!Send`）：嵌套深度和预留行都记在线程本地，凭证在别的线程上放掉，
/// 原来那个线程的深度就永远是 1，之后的请求会被当成「嵌套」而不检查额度。
#[must_use = "凭证要一直拿到请求结束并记完账；写成 `check_before_request(..)?;` 会立刻放掉，预留当场被取消"]
pub struct SpendPermit {
    outermost: bool,
    _not_send: PhantomData<*const ()>,
}

impl Drop for SpendPermit {
    fn drop(&mut self) {
        PERMIT_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
        if self.outermost {
            // 到这里还在，说明这次请求没有记账就结束了（出错、panic）：
            // 最后一次尝试可能已经发出去了（留提示词那部分），加上更早失败但可能计费的那些
            let earlier = EXTRA_TOKENS.with(Cell::take);
            if let Some(reservation) = RESERVATION.with(|slot| slot.borrow_mut().take()) {
                let kept = reservation.input_estimate.saturating_add(earlier);
                #[cfg(test)]
                crate::ai::deadline_trace::mark("settle-start");
                if let Err(error) =
                    cancel_reservation(&reservation, &jobs::now_db_time(), kept, true)
                {
                    eprintln!("旧版 AI 的预留没有收尾：{error}");
                }
                #[cfg(test)]
                crate::ai::deadline_trace::mark("settled");
            }
            MAYBE_BILLED.with(|flag| flag.set(false));
        }
    }
}

pub fn check_before_request(prompt: &str) -> Result<SpendPermit, String> {
    begin(database_in_use().as_deref(), prompt)
}

pub(crate) fn check_before_embedding_request(input: &str) -> Result<SpendPermit, String> {
    begin_with_policy(database_in_use().as_deref(), input, Policy::Embedding)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Demand {
    Read,
    Search,
}
pub(crate) fn on_demand(prompt: &str, purpose: Demand, cap: u32) -> Result<SpendPermit, String> {
    if cap == 0 || probing() || reranking() || PERMIT_DEPTH.with(Cell::get) != 0 {
        return Err(policy::UNCERTAIN.into());
    }
    let db = database_in_use().ok_or(policy::UNCERTAIN)?;
    begin_with_policy(Some(&db), prompt, Policy::Demand(purpose, cap))
}

fn begin(database: Option<&Path>, prompt: &str) -> Result<SpendPermit, String> {
    let policy = if probing() {
        Policy::Probe
    } else if reranking() {
        Policy::SolveRerank
    } else {
        Policy::Legacy
    };
    begin_with_policy(database, prompt, policy)
}

fn begin_with_policy(
    database: Option<&Path>,
    prompt: &str,
    policy: Policy,
) -> Result<SpendPermit, String> {
    let outermost = PERMIT_DEPTH.with(|depth| {
        let current = depth.get();
        depth.set(current + 1);
        current == 0
    });
    // 提前返回时这个凭证被放掉：深度减回去，最外层没有预留行可收
    let permit = SpendPermit {
        outermost,
        _not_send: PhantomData,
    };
    if !outermost {
        if policy == Policy::Embedding {
            return Err(format!("{REFUSAL_PREFIX}生成向量需要独立的额度预留。"));
        }
        return Ok(permit);
    }
    MAYBE_BILLED.with(|flag| flag.set(false));
    EXTRA_TOKENS.with(|extra| extra.set(0));
    let Some(database) = database else {
        // 没装闸：单元测试里不拦；正式运行时拒绝
        if cfg!(test) {
            return Ok(permit);
        }
        return Err(format!(
            "{REFUSAL_PREFIX}每天额度的检查还没有准备好，AI 功能先不能用。重新打开应用再试。"
        ));
    };
    let input = estimate_tokens(prompt);
    let estimated = if let Policy::Demand(_, cap) = policy {
        input
            .saturating_add(u64::from(cap))
            .max(jobs::TIMEOUT_ATTEMPT_TOKEN_ESTIMATE as u64)
    } else if policy == Policy::SolveRerank {
        input
            .saturating_add(4096)
            .max(jobs::TIMEOUT_ATTEMPT_TOKEN_ESTIMATE as u64)
    } else if policy == Policy::Probe {
        input.saturating_add(32)
    } else if policy == Policy::Embedding {
        input.max(1)
    } else {
        input.saturating_add(MIN_OUTPUT_ALLOWANCE_TOKENS.max(input))
    };
    let generation = generation_for_request(database)?;
    let _active = generation.enter()?;
    let id = reserve_with(database, &jobs::now_db_time(), estimated, policy)?;
    RESERVATION.with(|slot| {
        *slot.borrow_mut() = Some(Reservation {
            database: database.to_path_buf(),
            generation,
            id,
            input_estimate: input,
            reserved_total: estimated,
            tag: policy.tag(),
        });
    });
    Ok(permit)
}

/// 最后一次尝试被服务商直接拒绝（4xx：密钥 / 模型 / 额度 / 参数不对、限流）或根本没连上：这一次没有计费，
/// 把预留还回去，只留更早失败但可能计费的尝试（`account_failed_attempt` 记下的），没有的话不留任何用量。
/// 不调用的话，预留行会在凭证放掉时留下提示词那部分的估计用量——一把错的密钥、一个配错的模型，
/// 整批解析连失败 20 多次，就在账本里记下 9 万多 token、什么也没花，把队列和所有旧功能锁 24 小时。
/// 最近这次尝试如果可能已经到了服务商那里（`mark_possibly_billed` 之后），就什么也不退：留给凭证放掉时按「可能计费」收尾。
pub fn release_unbilled() {
    if MAYBE_BILLED.with(Cell::get) {
        return;
    }
    let Some(reservation) = RESERVATION.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    let earlier = EXTRA_TOKENS.with(Cell::get);
    match cancel_reservation(&reservation, &jobs::now_db_time(), earlier, earlier > 0) {
        Ok(()) => EXTRA_TOKENS.with(|extra| extra.set(0)),
        Err(error) => {
            eprintln!("旧版 AI 的预留没有退回：{error}");
            // 没退成：把预留放回去，凭证放掉时会收尾成「已取消 + 提示词那部分」，不会留下一条永远 running 的行
            RESERVATION.with(|slot| *slot.borrow_mut() = Some(reservation));
        }
    }
}

/// 最近这次尝试可能已经到了服务商那里（流式请求收到了状态行；超时或读到一半断了）。
/// 只有明确拒绝才可回退。
pub fn mark_possibly_billed() {
    MAYBE_BILLED.with(|flag| flag.set(true));
}

pub(crate) fn possibly_billed() -> bool {
    MAYBE_BILLED.with(Cell::get)
}

/// 普通请求被接受与否不明，按此次授权时实际预留量保护，不能扩大成新的请求额度。
pub(crate) fn retain_reservation() {
    mark_possibly_billed();
    RESERVATION.with(|slot| {
        if let Some(r) = slot.borrow().as_ref() {
            let amount = r.reserved_total.saturating_sub(r.input_estimate);
            EXTRA_TOKENS.with(|value| value.set(amount.max(value.get())));
        }
    })
}

/// 一次可能已计费的尝试失败了，但请求还会继续（5xx 后重试、流式失败后回退到普通请求）：
/// 把这次尝试提示词的估计用量记下，最后结算（或收尾）时一起算进去——否则只有最后一次的用量进账本。
#[cfg(test)]
pub fn account_failed_attempt() {
    let input = RESERVATION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(0, |reservation| reservation.input_estimate)
    });
    EXTRA_TOKENS.with(|extra| extra.set(extra.get().saturating_add(input)));
    MAYBE_BILLED.with(|flag| flag.set(false));
}

/// 流式请求失败、马上要回退到普通请求：流式那次如果可能已经计费，就把它记下。
#[cfg(test)]
pub fn account_failed_stream() {
    if MAYBE_BILLED.with(Cell::get) {
        account_failed_attempt();
    }
}

/// 等了很久才失败、没拿到可用回复，但服务商多半已经在算的这一次（最终超时：请求发出去了，一直等到时限也没等到回应；
/// 等了一阵才回的 5xx；等了一阵才断开的连接；响应体一直读不完）。已经写出来的会计费，只留「提示词那部分」会明显偏低。
/// 这一次在账本里记 **max(`jobs::TIMEOUT_ATTEMPT_TOKEN_ESTIMATE`，提示词估计 + 输出上限)**：
/// 不少于队列对超时的记法（1 万），提示词很长时再按最坏情形（把输出额度写满）往上补；`max_output_tokens` 没有上限就传 0。
/// 做法：把「提示词估计之外还要补的部分」（上面那个数减去提示词估计，不会是负数）加进 `EXTRA_TOKENS`，
/// 凭证放掉时（`SpendPermit::drop`，没改）和提示词那部分一起结算，所以这一行 = 上面那个数，再加上更早失败的尝试。
/// 这次尝试之后也标成「可能已计费」，之后不会被 `release_unbilled` 退回。
/// 探测使用受 32 token 输出限制的原预留，不借用精选的一万估值。
pub fn account_slow_failure(max_output_tokens: u64) {
    let Some((input, probe_estimate)) = RESERVATION.with(|slot| {
        slot.borrow().as_ref().map(|r| {
            (
                r.input_estimate,
                (r.tag == "probe").then_some(r.reserved_total),
            )
        })
    }) else {
        return;
    };
    let timeout_floor = u64::try_from(jobs::TIMEOUT_ATTEMPT_TOKEN_ESTIMATE).unwrap_or(0);
    let floor = probe_estimate
        .unwrap_or_else(|| timeout_floor.max(input.saturating_add(max_output_tokens)));
    let top_up = floor.saturating_sub(input);
    EXTRA_TOKENS.with(|extra| extra.set(extra.get().saturating_add(top_up)));
    MAYBE_BILLED.with(|flag| flag.set(true));
}

/// `usage` 是服务商回的真实用量（输入，输出）；没有、或不可信就按文字估。
pub fn record_after_request(
    provider: &str,
    model: &str,
    prompt: &str,
    content: &str,
    usage: Option<(u64, u64)>,
) -> Result<(), String> {
    record_checked(
        database_in_use().as_deref(),
        provider,
        model,
        prompt,
        content,
        usage,
    )
}

#[cfg(test)]
fn record(
    database: Option<&Path>,
    provider: &str,
    model: &str,
    prompt: &str,
    content: &str,
    usage: Option<(u64, u64)>,
) {
    record_checked(database, provider, model, prompt, content, usage).unwrap();
}

pub(crate) fn record_receipt(
    provider: &str,
    model: &str,
    prompt: &str,
    content: &str,
    receipt: crate::ai::receipt::Receipt,
) -> Result<(), String> {
    record_parts(
        database_in_use().as_deref(),
        provider,
        model,
        prompt,
        content,
        receipt,
    )
}

fn record_checked(
    database: Option<&Path>,
    provider: &str,
    model: &str,
    prompt: &str,
    content: &str,
    usage: Option<(u64, u64)>,
) -> Result<(), String> {
    record_parts(
        database,
        provider,
        model,
        prompt,
        content,
        usage
            .map(|(i, o)| crate::ai::receipt::Receipt::new(Some(i), Some(o)))
            .unwrap_or_default(),
    )
}
fn record_parts(
    database: Option<&Path>,
    provider: &str,
    model: &str,
    prompt: &str,
    content: &str,
    receipt: crate::ai::receipt::Receipt,
) -> Result<(), String> {
    let Some(database) = database else {
        return if cfg!(test) {
            Ok(())
        } else {
            Err(policy::UNCERTAIN.into())
        };
    };
    let Some(r) = RESERVATION.with(|s| s.borrow_mut().take()) else {
        return Err("AI 额度：没有可结算的原请求，未新增账目。".into());
    };
    if r.database != database {
        return Err(policy::UNCERTAIN.into());
    }
    // 此凭证跨过网络等待；直到此处才进入原世代，迟到包不能写入同路径的新库。
    let _active = r.generation.enter()?;
    let real = receipt.full();
    let known = receipt.input.unwrap_or(0) + receipt.output.unwrap_or(0);
    let (i, o) = real.unwrap_or_else(|| {
        if receipt.partial() {
            let missing = if receipt.input.is_none() {
                estimate_tokens(prompt)
            } else {
                estimate_tokens(content)
            };
            // 单边回执保留原方向，未知侧至少补足本次预留，不能吞掉已知量。
            let hold = missing.max(1).max(r.reserved_total.saturating_sub(known));
            (
                receipt.input.unwrap_or(hold),
                receipt.output.unwrap_or(hold),
            )
        } else {
            let input = estimate_tokens(prompt);
            (
                input,
                estimate_tokens(content).max(r.reserved_total.saturating_sub(input)),
            )
        }
    });
    let earlier = EXTRA_TOKENS.with(Cell::take);
    let input = i.saturating_add(earlier);
    MAYBE_BILLED.with(|v| v.set(false));
    let now = jobs::now_db_time();
    if matches!(r.tag, SOLVE_RERANK_TAG | "probe" | "read" | "search") {
        if receipt.partial() {
            return ledger::partial(database, &r.id, &now, receipt, input + o);
        }
        return ledger::finish(database, &r.id, &now, input, o, true, real.is_none());
    }
    let pending = if real.is_some() {
        earlier
    } else {
        input.saturating_add(o).saturating_sub(known)
    };
    match legacy_receipts::settle(&r, &now, provider, model, input, o, pending) {
        Ok(true) => Ok(()),
        Ok(false) => Err("AI 额度：原请求已失效，未向当前库补记。".into()),
        Err(error) => {
            EXTRA_TOKENS.with(|n| {
                n.set(earlier.max(input.saturating_add(o).saturating_sub(r.input_estimate)))
            });
            RESERVATION.with(|slot| *slot.borrow_mut() = Some(r));
            Err(error)
        }
    }
}

/// 同步线程仅携带请求身份，每次物理发送仍须在控制锁内重新取得许可。
pub(crate) fn before_send() -> Result<(), String> {
    before_send_checked(&|| Ok(()))
}

pub(crate) fn before_send_checked(live: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
    let reservation = RESERVATION.with(|slot| slot.borrow().clone());
    let Some(r) = reservation else {
        return if cfg!(test) && database_in_use().is_none() {
            Ok(())
        } else {
            Err(policy::UNCERTAIN.into())
        };
    };
    let result = before_send_for(&r, EXTRA_TOKENS.with(Cell::get), live);
    if result.is_err() && !matches!(r.tag, SOLVE_RERANK_TAG | "probe" | "read" | "search") {
        release_unbilled();
    }
    result
}

pub(crate) fn redirect_gate() -> impl Fn() -> Result<(), String> + Send + Sync + 'static {
    let reservation = RESERVATION.with(|slot| slot.borrow().clone());
    let earlier = EXTRA_TOKENS.with(Cell::get);
    move || match &reservation {
        Some(r) => before_send_for(r, earlier, &|| Ok(())),
        None => Ok(()),
    }
}

fn before_send_for(
    r: &Reservation,
    earlier: u64,
    live: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    let _active = r.generation.enter()?;
    let now = jobs::now_db_time();
    if matches!(r.tag, SOLVE_RERANK_TAG | "probe" | "read" | "search") {
        return ledger::send_checked(&r.database, &r.id, &now, live);
    }
    jobs::with_paid_control(&jobs::queue_control_path(&r.database), |ctl| {
        let mut c = jobs::open_db(&r.database)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let held: u64 = tx
            .query_row(
                "SELECT reserved_tokens FROM ai_jobs WHERE id=?1 AND status='running'",
                [&r.id],
                |row| row.get(0),
            )
            .map_err(|_| policy::UNCERTAIN)?;
        if jobs::spend_blocked_by_unsettled(&tx)? {
            return Err(policy::UNCERTAIN.into());
        }
        let used = jobs::daily_tokens_used(&tx, ctl, &now)?.max(0) as u64;
        let need = r.reserved_total.saturating_add(earlier);
        refusal_for(ctl, used.saturating_sub(held), need, false)?;
        live()?;
        tx.execute("UPDATE ai_jobs SET started_at=coalesce(started_at,?4),input_tokens=input_tokens+?2,reserved_tokens=max(reserved_tokens,?3)
            WHERE id=?1 AND status='running' AND (started_at IS NULL OR reserved_tokens<?3)",
            params![r.id,need.saturating_sub(held),need,now]).map_err(|e|e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    })
}

/// 估算 token：中日韩文字约 1 个字 1 个 token，别的字符约 4 个字符 1 个 token。宁多勿少。
pub fn estimate_tokens(text: &str) -> u64 {
    let mut wide = 0_u64;
    let mut narrow = 0_u64;
    for ch in text.chars() {
        if is_wide(ch) {
            wide += 1;
        } else {
            narrow += 1;
        }
    }
    wide + narrow.div_ceil(4)
}

fn is_wide(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xFF00..=0xFFEF
    )
}

/// 旧功能始终检查暂停和每日额度，全量整理不豁免旧功能。
fn refusal_for(
    control: &jobs::QueueControl,
    used: u64,
    estimated: u64,
    _unlimited: bool,
) -> Result<(), String> {
    if control.pause_all_paid_ai {
        return Err(policy::GLOBAL.into());
    }
    if control.paused {
        return Err(format!(
            "{REFUSAL_PREFIX}后台自动整理当前是暂停状态。要继续后台整理，请到「设置 → 额度与自动整理」点「继续整理」。"
        ));
    }
    if control.daily_budget_tokens == 0 {
        return Err(format!(
            "{REFUSAL_PREFIX}每天自动整理额度是 0，后台整理未开启。要开启请到「设置 → 额度与自动整理」设置每天额度，或点「现在整理」。"
        ));
    }
    if used.saturating_add(estimated) > control.daily_budget_tokens {
        return Err(format!(
            "{REFUSAL_PREFIX}最近 24 小时已经用了约 {}（整理现有收藏用的不算），这一次预计还要约 {}，会超过每天 {} 的额度，所以没有发请求。过一阵额度恢复后再试，或到「设置 → 额度与自动整理」里调高每天额度；想马上整理完，可以点「现在整理」。",
            readable_tokens(used),
            readable_tokens(estimated),
            readable_tokens(control.daily_budget_tokens),
        ));
    }
    Ok(())
}

#[cfg(test)]
fn rerank_cap(control: &jobs::QueueControl, _scan: bool) -> u64 {
    policy::cap(control.on_demand_daily_budget_tokens)
}

#[cfg(test)]
fn refusal_for_rerank(
    control: &jobs::QueueControl,
    used: u64,
    need: u64,
    _scan: bool,
) -> Result<(), String> {
    policy::authorize(control, "solve-rerank", used, 0, used, need)
}

/// 最近 24 小时里「找方案」AI 精选用掉的（含在途预留）。口径和 `jobs::tokens_used_since` 一样，只是限定标记。
fn rerank_tokens_used_since(connection: &Connection, cutoff: &str) -> Result<i64, String> {
    jobs::estimates::rolling_tokens(connection, cutoff, Some(SOLVE_RERANK_TAG))
        .map_err(|error| format!("用量读取失败：{error}"))
}

/// 旧功能的预留（见 `reserve_with`）。
#[cfg(test)]
fn reserve_at(database_path: &Path, now: &str, estimated: u64) -> Result<String, String> {
    reserve_with(database_path, now, estimated, Policy::Legacy)
}

/// 在一个 `BEGIN IMMEDIATE` 里查额度并写一条 `running` 的预留行，返回这一行的 id。
/// 队列认领（`jobs::claim_next`）也是在 `BEGIN IMMEDIATE` 里算用量，后一个一定看得见前一个的预留。
/// 找方案 AI 精选的预留行同样占「最近 24 小时已用」（队列和旧功能都看得见），只是它自己的额度另算。
fn reserve_with(
    database_path: &Path,
    now: &str,
    estimated: u64,
    policy: Policy,
) -> Result<String, String> {
    if matches!(
        policy,
        Policy::SolveRerank | Policy::Probe | Policy::Demand(..)
    ) {
        return ledger::reserve(database_path, now, policy.tag(), estimated);
    }
    jobs::with_paid_control(&jobs::queue_control_path(database_path), |control| {
        let refuse = |error: String| format!("{REFUSAL_PREFIX}额度检查失败：{error}");
        let mut connection = jobs::open_db(database_path).map_err(refuse)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|error| refuse(error.to_string()))?;
        if jobs::spend_blocked_by_unsettled(&transaction).map_err(refuse)? {
            return Err(format!(
                "{REFUSAL_PREFIX}存在未结算用量，请先检查数据库后再试。"
            ));
        }
        let used = jobs::daily_tokens_used(&transaction, control, now)
            .map_err(refuse)?
            .max(0) as u64;
        refusal_for(control, used, estimated, false)?;
        let id: String = transaction
            .query_row("SELECT lower(hex(randomblob(8)))", [], |row| row.get(0))
            .map_err(|error| format!("{REFUSAL_PREFIX}额度预留失败：{error}"))?;
        let reserved = i64::try_from(estimated.min(MAX_RECORDED_TOKENS)).unwrap_or(0);
        let inserted = transaction
        .execute(
            "INSERT INTO ai_jobs(id, account_id, job_type, target_type, target_id, priority, status, attempts, max_attempts,
                                 prompt_version, input_tokens, output_tokens, created_at, started_at, updated_at, reserved_tokens, spend_scope)
             SELECT ?1, github_accounts.id, 'problem_answer', 'query', 'legacy-' || ?1, 9, 'running', 1, 1,
                    ?4, ?2, 0, ?3, NULL, ?3, ?2, 'background'
             FROM github_accounts
             ORDER BY github_accounts.updated_at DESC
             LIMIT 1",
            params![id, reserved, now, policy.tag()],
        )
        .map_err(|error| format!("{REFUSAL_PREFIX}额度预留失败：{error}"))?;
        if inserted == 0 {
            return Err(format!(
                "{REFUSAL_PREFIX}还没有连接 GitHub 账号，用量没法记账，所以 AI 功能先不能用。"
            ));
        }
        transaction
            .commit()
            .map_err(|error| format!("{REFUSAL_PREFIX}额度预留失败：{error}"))?;
        Ok(id)
    })
}

/// 预留行记成已取消，只留 `kept_tokens`（0 就是整个退回）：
/// - 没记账就结束：提示词那部分的估计用量，加上更早失败但可能计费的尝试；
/// - 最后一次尝试没有计费（`release_unbilled`）：只留更早失败但可能计费的那些。
fn cancel_reservation(
    reservation: &Reservation,
    now: &str,
    kept_tokens: u64,
    unknown_if_sent: bool,
) -> Result<(), String> {
    let _active = reservation.generation.enter()?;
    if matches!(
        reservation.tag,
        SOLVE_RERANK_TAG | "probe" | "read" | "search"
    ) {
        return ledger::finish(
            &reservation.database,
            &reservation.id,
            now,
            kept_tokens,
            0,
            false,
            unknown_if_sent,
        );
    }
    let mut connection = jobs::open_db(&reservation.database)?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if legacy_receipts::has_due(&tx, &reservation.id).map_err(|e| e.to_string())? {
        return Ok(()); // 回执已可靠保存；Drop 不能拿估值覆盖。
    }
    let kept = i64::try_from(kept_tokens.min(MAX_RECORDED_TOKENS)).unwrap_or(0);
    let retained:Option<i64>=tx.query_row(
            "UPDATE ai_jobs SET status='cancelled',input_tokens=CASE WHEN started_at IS NULL THEN 0 ELSE ?1 END,
             output_tokens=0,reserved_tokens=0,finished_at=?2,updated_at=?2
             WHERE id=?3 AND status='running' RETURNING input_tokens",
            params![kept, now, reservation.id],|r|r.get(0)
        ).optional().map_err(|error| format!("预留收尾失败：{error}"))?;
    if let Some(tokens) = retained {
        jobs::estimates::mark(&tx, &reservation.id, &reservation.id, tokens, 0)
            .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// 没有预留行可换时（连接测试、自检，或预留行被恢复动作取消了）：直接记成一条已完成的任务。
/// `problem_answer` 这个类型队列从不认领，`target_id` 每次不同，不会撞唯一索引。
#[cfg(test)]
fn record_at(
    database_path: &Path,
    now: &str,
    provider: &str,
    model: &str,
    input_tokens: u64,
    output_tokens: u64,
) -> Result<(), String> {
    record_at_tagged(
        database_path,
        now,
        provider,
        model,
        input_tokens,
        output_tokens,
        LEGACY_TAG,
    )
}

#[cfg(test)]
fn record_at_tagged(
    database_path: &Path,
    now: &str,
    provider: &str,
    model: &str,
    input_tokens: u64,
    output_tokens: u64,
    tag: &str,
) -> Result<(), String> {
    let connection = jobs::open_db(database_path)?;
    insert_ledger_row(
        &connection,
        now,
        provider,
        model,
        input_tokens,
        output_tokens,
        tag,
    )
}

#[cfg(test)]
fn insert_ledger_row(
    connection: &Connection,
    now: &str,
    provider: &str,
    model: &str,
    input_tokens: u64,
    output_tokens: u64,
    tag: &str,
) -> Result<(), String> {
    let input = i64::try_from(input_tokens.min(MAX_RECORDED_TOKENS)).unwrap_or(0);
    let output = i64::try_from(output_tokens.min(MAX_RECORDED_TOKENS)).unwrap_or(0);
    let inserted = connection
        .execute(
            "INSERT INTO ai_jobs(id, account_id, job_type, target_type, target_id, priority, status, attempts, max_attempts,
                                 provider, model, prompt_version, input_tokens, output_tokens, created_at, started_at, finished_at, updated_at)
             SELECT lower(hex(randomblob(8))), github_accounts.id, 'problem_answer', 'query', 'legacy-' || lower(hex(randomblob(8))),
                    9, 'succeeded', 1, 1, ?1, ?2, ?6, ?3, ?4, ?5, ?5, ?5, ?5
             FROM github_accounts
             ORDER BY github_accounts.updated_at DESC
             LIMIT 1",
            params![provider, model, input, output, now, tag],
        )
        .map_err(|error| format!("用量记账失败：{error}"))?;
    if inserted == 0 {
        return Err("还没有 GitHub 账号，这笔用量记不到任何人名下".to_owned());
    }
    Ok(())
}

/// 一万以上写成「x.x 万」，不到一万写成整数。
fn readable_tokens(tokens: u64) -> String {
    if tokens >= 10_000 {
        let tenths = tokens.saturating_add(500) / 1_000;
        format!("{}.{} 万 token", tenths / 10, tenths % 10)
    } else {
        format!("{tokens} token")
    }
}

/// 账本夹具：别的模块的测试（走真请求函数的记账测试）也用它。
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    pub(crate) struct Dir(PathBuf);

    impl Dir {
        pub(crate) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "fsl-spend-guard-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            let database = path.join("fox-stars-lab.sqlite3");
            // 用真的迁移建库：CHECK 约束、外键、唯一索引都和正式库一样
            crate::db::migrations::migrate_database(&database).unwrap();
            let connection = Connection::open(&database).unwrap();
            connection
                .execute_batch(
                    "INSERT INTO github_accounts(id, login, token_ref, updated_at) VALUES
                       ('old', 'olduser', 'test', '2020-01-01T00:00:00.000Z'),
                       ('acct', 'fox', 'test', '2026-10-01T00:00:00.000Z');",
                )
                .unwrap();
            Self(database)
        }

        pub(crate) fn path(&self) -> &Path {
            &self.0
        }

        /// 往账本里记一笔「后台整理」的用量（队列任务，不是旧功能的行）：测「队列额度被用光」时用。
        pub(crate) fn fill_background_usage_row(&self, tokens: i64) {
            let now = jobs::now_db_time();
            Connection::open(&self.0)
                .unwrap()
                .execute(
                    "INSERT INTO ai_jobs(id, account_id, job_type, target_type, target_id, priority, status, attempts, max_attempts,
                                         input_tokens, output_tokens, created_at, started_at, finished_at, updated_at)
                     VALUES (lower(hex(randomblob(8))), 'acct', 'repo_card', 'repository', lower(hex(randomblob(8))), 3, 'succeeded', 1, 1,
                             ?1, 0, ?2, ?2, ?2, ?2)",
                    params![tokens, now],
                )
                .unwrap();
        }

        pub(crate) fn control(&self, text: &str) {
            fs::write(jobs::queue_control_path(&self.0), text).unwrap();
        }

        pub(crate) fn used(&self) -> i64 {
            let now = jobs::now_db_time();
            let cutoff = jobs::shift_db_time(&now, -jobs::DAY_SECS).unwrap();
            let scoped:i64=Connection::open(&self.0).unwrap().query_row(
                "SELECT coalesce(sum(CASE WHEN settled_at IS NULL THEN reserved_tokens ELSE input_tokens+output_tokens END),0) FROM ai_spend_requests WHERE settled_at IS NULL OR estimated=1 OR settled_at>?1",
                [cutoff],|r|r.get(0)).unwrap();
            jobs::tokens_used_in_last_day(&self.0, &now).unwrap() + scoped
        }

        pub(crate) fn row(&self, sql: &str) -> (String, i64, i64) {
            Connection::open(&self.0)
                .unwrap()
                .query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
                .unwrap()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            if let Some(parent) = self.0.parent() {
                let _ = fs::remove_dir_all(parent);
            }
        }
    }

    impl Dir {
        /// 这个线程里的请求都记到这个库（没装全局闸门时的测试用；每个测试自己的线程，互不影响）。
        pub(crate) fn use_in_this_thread(&self) -> DatabaseScope {
            TEST_DATABASE.with(|slot| *slot.borrow_mut() = Some(self.0.clone()));
            DatabaseScope
        }
    }

    pub(crate) fn fill_background_usage(dir: &Dir, tokens: i64) {
        dir.fill_background_usage_row(tokens);
    }

    pub(crate) struct DatabaseScope;

    impl Drop for DatabaseScope {
        fn drop(&mut self) {
            TEST_DATABASE.with(|slot| *slot.borrow_mut() = None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Dir;
    use super::*;
    use std::sync::{Arc, Barrier};
    use std::thread;

    const BUDGET_100K: &str =
        r#"{"onDemandDailyBudgetTokens":100000,"dailyBudgetTokens":100000,"paused":false}"#;
    const BUDGET_600K: &str =
        r#"{"onDemandDailyBudgetTokens":600000,"dailyBudgetTokens":600000,"paused":false}"#;
    const LEGACY_ROW: &str =
        "SELECT status, input_tokens, output_tokens FROM ai_jobs WHERE target_id LIKE 'legacy-%'";
    const LEGACY_ROW_LATEST: &str = "SELECT status, input_tokens, output_tokens FROM ai_jobs WHERE target_id LIKE 'legacy-%' ORDER BY created_at DESC, rowid DESC LIMIT 1";

    #[test]
    fn nothing_is_blocked_without_a_guard_installed() {
        // 单元测试里没有 install：旧代码的测试不该被额度拦住
        let permit = check_before_request("任意提示词");
        assert!(permit.is_ok());
        drop(permit);
        record_after_request("openai", "m", "p", "c", None).unwrap();
    }

    #[test]
    fn zero_budget_refuses_with_a_plain_message() {
        let dir = Dir::new();
        let error = begin(Some(dir.path()), "提示词")
            .err()
            .expect("额度是 0 应拒绝");
        assert!(is_refusal(&error), "{error}");
        assert!(error.contains("额度是 0"), "{error}");
        assert_eq!(dir.used(), 0, "被拒绝不能留下预留");
    }

    #[test]
    fn paused_queue_refuses_even_with_budget() {
        let dir = Dir::new();
        dir.control(r#"{"dailyBudgetTokens":100000,"paused":true}"#);
        let error = begin(Some(dir.path()), "提示词").err().expect("暂停应拒绝");
        assert!(is_refusal(&error));
        assert!(error.contains("暂停"), "{error}");
    }

    #[test]
    fn a_reservation_is_written_and_the_queue_can_see_it() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        // 1000 个汉字 = 1000 输入 + max(3000, 1000) 输出余量 = 4000
        assert_eq!(dir.used(), 4000);
        let status = jobs::queue_status(dir.path()).unwrap();
        // 旧功能的预留行占额度（队列认领看得见），但不算队列任务：界面不该因此说「正在后台整理」
        assert_eq!(
            (status.running, status.queued, status.tokens_24h),
            (0, 0, 4000)
        );
        drop(permit);
    }

    #[test]
    fn two_requests_cannot_both_fit_when_only_one_does() {
        // 修复前「问额度」和「记账」是两步，两个请求同时问到「还有 10 万」、各花 6 万就是 12 万。
        // 要真正证明是 BEGIN IMMEDIATE 在串行化：输的一方必须是被正式拒绝（看到了对方的预留），
        // 而不是撞上 database is locked（用延迟事务也会「恰好一个成功」，但输的一方报的是锁错误）。循环多次，避免碰巧。
        for round in 0..8 {
            let dir = Dir::new();
            dir.control(BUDGET_100K);
            let now = jobs::now_db_time();
            let barrier = Arc::new(Barrier::new(2));
            let path = dir.path().to_path_buf();
            let handles: Vec<_> = (0..2)
                .map(|_| {
                    let barrier = Arc::clone(&barrier);
                    let path = path.clone();
                    let now = now.clone();
                    thread::spawn(move || {
                        barrier.wait();
                        reserve_at(&path, &now, 60_000)
                    })
                })
                .collect();
            let outcomes: Vec<Result<String, String>> = handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect();
            let wins = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
            assert_eq!(wins, 1, "第 {round} 轮：{outcomes:?}");
            let loser = outcomes
                .iter()
                .find_map(|outcome| outcome.as_ref().err())
                .unwrap();
            assert!(
                loser.contains("所以没有发请求"),
                "第 {round} 轮：输的一方应该是被正式拒绝，不是锁错误：{loser}"
            );
            assert_eq!(dir.used(), 60_000);
        }
    }

    #[test]
    fn headroom_decides_and_the_message_says_why() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let now = jobs::now_db_time();
        reserve_at(dir.path(), &now, 60_000).unwrap();
        reserve_at(dir.path(), &now, 40_000).unwrap();
        let error = reserve_at(dir.path(), &now, 1).unwrap_err();
        assert!(is_refusal(&error));
        assert!(error.contains("10.0 万"), "{error}");
        assert!(error.contains("所以没有发请求"), "{error}");
    }

    #[test]
    fn recording_replaces_the_estimate_with_the_real_usage() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(500)).expect("应通过");
        assert_eq!(dir.used(), 500 + 3000);
        record(
            Some(dir.path()),
            "openai",
            "gpt",
            "p",
            "c",
            Some((1200, 345)),
        );
        assert_eq!(dir.used(), 1545, "预估换成真实用量，不叠加");
        let (status, input, output) = dir.row(LEGACY_ROW);
        assert_eq!((status.as_str(), input, output), ("succeeded", 1200, 345));
        // 结束时预留行已经换掉了，放掉凭证不能再改它
        drop(permit);
        assert_eq!(dir.used(), 1545);
    }

    #[test]
    fn a_request_that_never_records_keeps_only_the_prompt_estimate() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(2000)).expect("应通过");
        assert_eq!(dir.used(), 2000 + 3000);
        before_send().unwrap();
        drop(permit);
        // 出错 / panic：请求发出去了才可能计费，输出那部分没有，只留提示词那部分
        assert_eq!(dir.used(), 2000);
        let (status, _, _) = dir.row(LEGACY_ROW);
        assert_eq!(status, "cancelled");
    }

    #[test]
    fn nested_permits_reserve_once_and_the_fallback_settles_the_outer_row() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let outer = begin(Some(dir.path()), "外层").expect("应通过");
        let inner =
            begin(Some(dir.path()), "内层（流式失败后的普通请求）").expect("嵌套不能被拒绝");
        let rows: i64 = Connection::open(dir.path())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM ai_jobs WHERE target_id LIKE 'legacy-%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rows, 1, "只有最外层预留");
        record(Some(dir.path()), "openai", "m", "p", "c", Some((100, 20)));
        drop(inner);
        drop(outer);
        assert_eq!(dir.used(), 120);
    }

    #[test]
    fn probe_skips_the_check_but_still_records() {
        let dir = Dir::new();
        // 额度是 0，探测照样放行；用量照样记账（没有预留行，直接记一条）
        let permit = probe(|| begin(Some(dir.path()), "测试连接")).expect("探测不看额度");
        before_send().unwrap();
        record(
            Some(dir.path()),
            "openai",
            "m",
            "测试连接",
            "OK",
            Some((50, 5)),
        );
        drop(permit);
        assert_eq!(dir.used(), 55);
        // 探测之外仍然拦
        assert!(begin(Some(dir.path()), "别的请求").is_err());
        assert!(!probing());
    }

    #[test]
    fn an_implausible_usage_is_replaced_by_the_estimate() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let _permit = begin(Some(dir.path()), &"说".repeat(100)).expect("应通过");
        // 服务商回了一个离谱的用量（几十亿）：不能让它把当天额度整个占满，改按文字估；
        // 文字只有 150，但有预留在（100 + 3000 = 3100），记账不低于预留
        record(
            Some(dir.path()),
            "openai",
            "m",
            &"说".repeat(100),
            &"答".repeat(50),
            Some((4_000_000_000, 9)),
        );
        assert_eq!(dir.used(), 3100);
    }

    #[test]
    fn without_any_account_the_request_is_refused_and_recording_errors() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        Connection::open(dir.path())
            .unwrap()
            .execute("DELETE FROM github_accounts", [])
            .unwrap();
        let error = begin(Some(dir.path()), "提示词")
            .err()
            .expect("没有账号应拒绝");
        assert!(is_refusal(&error));
        assert!(error.contains("账号"), "{error}");
        let error =
            record_at(dir.path(), &jobs::now_db_time(), "openai", "m", 100, 10).unwrap_err();
        assert!(error.contains("账号"), "{error}");
    }

    #[test]
    fn absurd_usage_is_clamped_so_the_ledger_sum_cannot_overflow() {
        let dir = Dir::new();
        dir.control(r#"{"dailyBudgetTokens":100000}"#);
        for _ in 0..3 {
            record_at(
                dir.path(),
                &jobs::now_db_time(),
                "openai",
                "m",
                u64::MAX,
                u64::MAX,
            )
            .unwrap();
        }
        assert_eq!(dir.used(), 3 * 2 * MAX_RECORDED_TOKENS as i64);
    }

    #[test]
    fn a_crash_leaves_a_reservation_that_still_counts_in_the_window() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        // 模拟崩溃：不走 Drop，预留行留在 running（用量照旧计入窗口，队列认领看得见它）
        std::mem::forget(permit);
        RESERVATION.with(|slot| slot.borrow_mut().take());
        PERMIT_DEPTH.with(|depth| depth.set(0));
        assert_eq!(dir.used(), 4000);
        let (status, _, _) = dir.row(LEGACY_ROW);
        assert_eq!(status, "running");
    }

    #[test]
    fn estimate_counts_chinese_as_one_token_per_character() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens("中文说明"), 4);
        assert_eq!(estimate_tokens("中文 ab"), 2 + 1);
        // 旧估法是字符数 / 4：一段 1000 字的中文只估 250，低估四倍
        let chinese: String = "说".repeat(1000);
        assert_eq!(estimate_tokens(&chinese), 1000);
    }

    #[test]
    fn readable_tokens_are_short_and_plain() {
        assert_eq!(readable_tokens(0), "0 token");
        assert_eq!(readable_tokens(9_999), "9999 token");
        assert_eq!(readable_tokens(10_000), "1.0 万 token");
        assert_eq!(readable_tokens(138_651), "13.9 万 token");
        assert_eq!(readable_tokens(100_000), "10.0 万 token");
    }

    #[test]
    fn a_rejected_request_gives_the_whole_reservation_back() {
        // 一把错的密钥、一个配错的模型：整批解析连失败 20 多次，不能在账本里留下 9 万多 token、什么也没花
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        for _ in 0..30 {
            let permit = begin(Some(dir.path()), &"说".repeat(2000)).expect("每次都应通过");
            before_send().unwrap();
            release_unbilled();
            drop(permit);
        }
        assert_eq!(dir.used(), 0, "被拒绝的请求没有计费，一分都不该留");
        let (status, input, output) = dir.row(LEGACY_ROW_LATEST);
        assert_eq!((status.as_str(), input, output), ("cancelled", 0, 0));
        // 没退回的对照（超时 / 5xx，不确定是否计费）：留提示词那部分
        let permit = begin(Some(dir.path()), &"说".repeat(2000)).expect("应通过");
        before_send().unwrap();
        drop(permit);
        assert_eq!(dir.used(), 2000);
    }

    #[test]
    fn a_stream_without_usage_never_settles_below_the_reservation() {
        // 流式回复没有用量，推理模型的思考 token 又不在文字里：只按文字估会比真实少得多，
        // 甚至把预留压低（6k 预留结算成 1.5k）。这种情况记账不能比预留少。
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        assert_eq!(dir.used(), 4000);
        record(
            Some(dir.path()),
            "openai",
            "m",
            &"说".repeat(1000),
            "短",
            None,
        );
        assert_eq!(dir.used(), 4000, "没有用量：不低于预留 4000");
        drop(permit);
        // 文字估得比预留还多（输出很长）：按文字估
        let permit = begin(Some(dir.path()), "短").expect("应通过");
        record(
            Some(dir.path()),
            "openai",
            "m",
            "短",
            &"答".repeat(9000),
            None,
        );
        drop(permit);
        assert_eq!(dir.used(), 4000 + 1 + 9000);
    }

    #[test]
    fn a_failed_settle_puts_the_reservation_back_so_nothing_stays_running() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        account_failed_attempt();
        // 把预留指向一个打不开的路径，让结算失败（重试 3 次后放弃）
        let bogus = dir
            .path()
            .with_file_name("not-a-dir")
            .join("x")
            .join("y.sqlite3");
        RESERVATION.with(|slot| {
            if let Some(reservation) = slot.borrow_mut().as_mut() {
                reservation.database = bogus.clone();
            }
        });
        assert!(record_checked(Some(&bogus), "openai", "m", "p", "c", Some((10, 5))).is_err());
        let restored = RESERVATION.with(|slot| slot.borrow().is_some());
        assert!(restored, "结算失败要把预留放回去，凭证放掉时才有人收尾");
        // 收尾：指回真的库，让凭证放掉时能把它记成已取消
        RESERVATION.with(|slot| {
            if let Some(reservation) = slot.borrow_mut().as_mut() {
                reservation.database = dir.path().to_path_buf();
            }
        });
        drop(permit);
        let (status, input, _) = dir.row(LEGACY_ROW);
        assert_eq!(status, "cancelled", "不能留下一条永远 running 的行");
        assert_eq!(
            input,
            1000 + 1000,
            "结算失败时，更早失败的那次尝试（1000）也要留着，和最后一次的提示词估计（1000）一起收尾"
        );
    }

    #[test]
    fn an_earlier_possibly_billed_attempt_survives_a_later_unbilled_one() {
        // 第一次尝试 5xx（可能已计费）、重试时被限流 / 被拒（肯定没计费）：不能把整笔预留退光，
        // 否则第一次那笔可能的花费就从账本里消失了
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        account_failed_attempt();
        release_unbilled();
        drop(permit);
        assert_eq!(dir.used(), 1000, "只留更早那次的提示词估计，最后一次没计费");
        let (status, input, output) = dir.row(LEGACY_ROW_LATEST);
        assert_eq!((status.as_str(), input, output), ("cancelled", 1000, 0));
    }

    #[test]
    fn earlier_failed_attempts_are_added_to_the_settled_usage() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        account_failed_attempt();
        account_failed_attempt();
        record(
            Some(dir.path()),
            "openai",
            "m",
            &"说".repeat(1000),
            "答",
            Some((500, 100)),
        );
        drop(permit);
        let (status, input, output) = dir.row(LEGACY_ROW_LATEST);
        assert_eq!(
            (status.as_str(), input, output),
            ("succeeded", 500 + 2 * 1000, 100),
            "两次失败的尝试各按提示词估计记一笔，加上最后成功那次的真实用量"
        );
        assert_eq!(dir.used(), 2600);
    }

    #[test]
    fn a_possibly_billed_attempt_is_never_released() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        mark_possibly_billed();
        release_unbilled();
        drop(permit);
        assert_eq!(
            dir.used(),
            1000,
            "这次尝试可能已经计费，不能退，只留提示词那部分"
        );
    }

    #[test]
    fn a_stream_that_never_reached_the_provider_leaves_nothing_behind() {
        // 流式请求连接失败 / 被 4xx 拒绝：没有 mark，回退的普通请求也被拒——整笔退回，一个字都不留
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        account_failed_stream();
        release_unbilled();
        drop(permit);
        assert_eq!(dir.used(), 0);
    }

    #[test]
    fn a_stream_that_may_have_been_billed_is_counted_before_the_fallback() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        mark_possibly_billed();
        account_failed_stream();
        assert!(
            !MAYBE_BILLED.with(Cell::get),
            "记下之后标记要清掉，回退的普通请求自己重新判断"
        );
        // 回退的普通请求被 4xx 拒了：退回它自己那部分，流式那次留着
        release_unbilled();
        drop(permit);
        assert_eq!(dir.used(), 1000);
    }

    #[test]
    fn a_failed_release_puts_the_reservation_back_so_nothing_stays_running() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        RESERVATION.with(|slot| {
            if let Some(reservation) = slot.borrow_mut().as_mut() {
                reservation.database = dir
                    .path()
                    .with_file_name("not-a-dir")
                    .join("x")
                    .join("y.sqlite3");
            }
        });
        release_unbilled();
        assert!(
            RESERVATION.with(|slot| slot.borrow().is_some()),
            "没退成要把预留放回去，凭证放掉时才有人收尾"
        );
        RESERVATION.with(|slot| {
            if let Some(reservation) = slot.borrow_mut().as_mut() {
                reservation.database = dir.path().to_path_buf();
            }
        });
        drop(permit);
        let (status, input, _) = dir.row(LEGACY_ROW);
        assert_eq!(status, "cancelled", "不能留下一条永远 running 的行");
        assert_eq!(input, 1000);
    }

    #[test]
    fn accounting_state_does_not_leak_into_the_next_request() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        before_send().unwrap();
        account_failed_attempt();
        mark_possibly_billed();
        drop(permit);
        let before = dir.used();
        assert_eq!(before, 2000, "这一次：更早 1000 + 最后一次 1000");
        let permit = begin(Some(dir.path()), &"说".repeat(1000)).expect("应通过");
        release_unbilled();
        drop(permit);
        assert_eq!(
            dir.used(),
            before,
            "上一次的「可能计费」标记和累计不能带进下一次请求：这一次被拒绝，应当整笔退回"
        );
    }

    // —— 全量整理只豁免整理任务，旧版功能照常检查每日额度 ——

    /// 控制文件：每天额度 `budget`，并且全量整理从 `started_at` 开始、预计整理 `total` 个。
    fn control_with_full_scan(budget: u64, paused: bool, started_at: &str, total: i64) -> String {
        format!(
            r#"{{"dailyBudgetTokens":{budget},"paused":{paused},"fullScan":{{"startedAt":"{started_at}","until":"{}","total":{total}}}}}"#,
            jobs::shift_db_time(started_at, jobs::FULL_SCAN_SECS).unwrap()
        )
    }

    #[test]
    fn a_full_scan_does_not_let_legacy_requests_bypass_the_daily_budget() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        // 额度 10 万，24 小时已经用了 13 万
        dir.control(BUDGET_100K);
        record_at(dir.path(), &now, "p", "m", 90_000, 40_000).unwrap();
        let error = begin(Some(dir.path()), &"说".repeat(1000))
            .err()
            .expect("每天额度模式下应拒绝");
        assert!(is_refusal(&error), "{error}");
        assert!(
            error.contains("现在整理"),
            "拒绝的话要告诉他还有这条路：{error}"
        );
        // 全量整理进行中，旧版调用仍不能绕过额度。
        dir.control(&control_with_full_scan(100_000, false, &now, 300));
        assert!(begin(Some(dir.path()), &"说".repeat(1000)).is_err());
        assert_eq!(dir.used(), 130_000);
        // 日常额度关着（0）也一样
        dir.control(&control_with_full_scan(0, false, &now, 300));
        assert!(begin(Some(dir.path()), "提示词").is_err());
    }

    #[test]
    fn unsettled_ledger_blocks_legacy_and_rerank_but_not_probes() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        dir.control(BUDGET_100K);
        let conn = Connection::open(dir.path()).unwrap();
        conn.execute("INSERT INTO ai_jobs(id, account_id, job_type, target_type, target_id, status, prompt_version, input_tokens, updated_at) VALUES ('blocked', (SELECT id FROM github_accounts LIMIT 1), 'repo_card', 'repository', 'blocked', 'running', 'accounting-unsettled', 12000, ?1)", [&now]).unwrap();
        for policy in [Policy::Legacy, Policy::SolveRerank] {
            let error = reserve_with(dir.path(), &now, 4_000, policy).unwrap_err();
            assert!(is_refusal(&error));
            assert!(error.contains("未结算"));
        }
        let permit = probe(|| begin(Some(dir.path()), "连接测试")).expect("连接测试仍可用");
        drop(permit);
        assert_eq!(dir.used(), 12_000);
    }

    #[test]
    fn a_full_scan_does_not_override_a_pause_or_outlive_its_48_hours() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        record_at(dir.path(), &now, "p", "m", 90_000, 40_000).unwrap();
        dir.control(&control_with_full_scan(100_000, true, &now, 300));
        let error = begin(Some(dir.path()), "提示词")
            .err()
            .expect("暂停时应拒绝");
        assert!(error.contains("暂停"), "{error}");
        // 开始于 49 小时前：已经到时间，回到每天额度
        let long_ago = jobs::shift_db_time(&now, -49 * 3600).unwrap();
        dir.control(&control_with_full_scan(100_000, false, &long_ago, 300));
        let error = begin(Some(dir.path()), "提示词")
            .err()
            .expect("到时间之后应按每天额度拒绝");
        assert!(error.contains("额度"), "{error}");
    }

    #[test]
    fn a_full_scan_past_its_ceiling_uses_the_daily_budget_without_unlimited_access() {
        // 预计只有 1 个：刹车线 300 万。超过后取消不限额，整理用量仍不占每日额度。
        let dir = Dir::new();
        let now = jobs::now_db_time();
        dir.control(&control_with_full_scan(100_000, false, &now, 1));
        record_at(dir.path(), &now, "p", "m", 3_000_000, 1).unwrap();
        let conn = Connection::open(dir.path()).unwrap();
        conn.execute("UPDATE ai_jobs SET job_type = 'repo_card'", [])
            .unwrap();
        let control = jobs::read_control(&jobs::queue_control_path(dir.path()));
        assert!(!jobs::full_scan_open(&conn, &control, &now));
        assert_eq!(jobs::daily_tokens_used(&conn, &control, &now).unwrap(), 0);
        assert!(reserve_with(dir.path(), &now, 4_000, Policy::Legacy).is_ok());
        assert_eq!(dir.used(), 3_004_001, "按每天额度放行，预留照常记账");
        assert_eq!(
            jobs::daily_tokens_used(&conn, &control, &now).unwrap(),
            4_000,
            "旧功能预留即使在全量整理时段也计入每日额度"
        );

        // 开始前的自动用量超过 10 万：同一个请求必须按每天额度拒绝。
        let before = jobs::shift_db_time(&now, -1).unwrap();
        record_at(dir.path(), &before, "p", "m", 100_001, 0).unwrap();
        assert_eq!(
            jobs::daily_tokens_used(&conn, &control, &now).unwrap(),
            104_001
        );
        let used_before = dir.used();
        let error = reserve_with(dir.path(), &now, 4_000, Policy::Legacy).unwrap_err();
        assert!(is_refusal(&error), "{error}");
        assert_eq!(
            error,
            refusal_for(&control, 104_001, 4_000, false).unwrap_err()
        );
        assert_eq!(dir.used(), used_before, "被拒绝不能留下预留");
    }

    #[test]
    fn a_permit_cannot_cross_threads() {
        // 编译期性质：SpendPermit 含 PhantomData<*const ()>，不是 Send。
        // 用「自动引用」的小技巧在运行期读出来：只有 T: Send 时 Probe::<T>::IS_SEND 才取到 true，否则退到 trait 里的 false。
        trait NotSend {
            const IS_SEND: bool = false;
        }
        impl<T: ?Sized> NotSend for T {}
        struct Probe<T: ?Sized>(PhantomData<T>);
        #[allow(dead_code)]
        impl<T: ?Sized + Send> Probe<T> {
            const IS_SEND: bool = true;
        }
        assert!(
            !<Probe<SpendPermit>>::IS_SEND,
            "凭证不能是 Send：在别的线程放掉会让原线程的嵌套深度卡在 1，之后的请求不再检查额度"
        );
        assert!(<Probe<String>>::IS_SEND, "探针本身要能认出 Send 的类型");
    }

    // ───────────── 「找方案」AI 精选：自己的额度，同一本账 ─────────────

    const RERANK_ROW: &str = "SELECT status, CASE WHEN settled_at IS NULL THEN reserved_tokens ELSE input_tokens END, output_tokens FROM ai_spend_requests WHERE usage_scope = 'solve-rerank' ORDER BY reserved_at DESC, rowid DESC LIMIT 1";

    fn rerank_begin(dir: &Dir, prompt: &str) -> Result<SpendPermit, String> {
        let permit = solve_rerank(|| begin(Some(dir.path()), prompt))?;
        before_send()?;
        Ok(permit)
    }

    #[test]
    fn legacy_and_rerank_reservations_work_immediately_after_a_large_full_scan() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        let start = jobs::shift_db_time(&now, -7200).unwrap();
        let inside = jobs::shift_db_time(&now, -5400).unwrap();
        let finish = jobs::shift_db_time(&now, -3600).unwrap();
        dir.control(
            r#"{"dailyBudgetTokens":50000,"onDemandDailyBudgetTokens":50000,"paused":false}"#,
        );
        jobs::begin_full_scan(&jobs::queue_control_path(dir.path()), &start, 400).unwrap();
        record_at(dir.path(), &inside, "fake", "fake", 2_000_000, 1_000_000).unwrap();
        let conn = Connection::open(dir.path()).unwrap();
        conn.execute("UPDATE ai_jobs SET job_type = 'repo_card'", [])
            .unwrap();
        jobs::stop_full_scan(&conn, &jobs::queue_control_path(dir.path()), &finish).unwrap();
        record_at(dir.path(), &now, "fake", "fake", 40_000, 0).unwrap();
        let control = jobs::read_control(&jobs::queue_control_path(dir.path()));
        assert!(
            control.full_scan.is_none(),
            "已经收尾，不能靠不限额绕过每日闸门"
        );
        assert_eq!(
            jobs::daily_tokens_used(&conn, &control, &now).unwrap(),
            40_000
        );
        assert!(reserve_with(dir.path(), &now, 5_000, Policy::Legacy).is_ok());
        assert!(reserve_with(dir.path(), &now, 5_000, Policy::SolveRerank).is_ok());
        assert_eq!(
            jobs::daily_tokens_used(&conn, &control, &now).unwrap(),
            45_000
        );
        assert_eq!(dir.used(), 3_050_000, "全部真实用量和预留照常记账");
        assert!(reserve_with(dir.path(), &now, 5_000, Policy::Legacy).is_ok());
        let error = reserve_with(dir.path(), &now, 1, Policy::Legacy).unwrap_err();
        assert_eq!(
            error,
            refusal_for(&control, 50_000, 1, false).unwrap_err(),
            "自动用量超额度时原拒绝文案保持不变"
        );
    }

    #[test]
    fn daily_exclusions_leave_rerank_own_allowance_and_automatic_refusals_unchanged() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        let start = jobs::shift_db_time(&now, -7200).unwrap();
        let inside = jobs::shift_db_time(&now, -5400).unwrap();
        let finish = jobs::shift_db_time(&now, -3600).unwrap();
        dir.control(
            &serde_json::json!({
                "onDemandDailyBudgetTokens":50_000,"dailyBudgetTokens": 50_000, "paused": false,
                "recentFullScans": [{"startedAt": start, "finishedAt": finish}]
            })
            .to_string(),
        );
        // AI 精选即使落在全量整理时段里，自己的这份额度也照样计入，不改原口径。
        record_at_tagged(
            dir.path(),
            &inside,
            "fake",
            "fake",
            25_000,
            0,
            SOLVE_RERANK_TAG,
        )
        .unwrap();
        record_at(dir.path(), &now, "fake", "fake", 50_001, 0).unwrap();
        let control = jobs::read_control(&jobs::queue_control_path(dir.path()));
        let conn = Connection::open(dir.path()).unwrap();
        assert_eq!(
            jobs::daily_tokens_used(&conn, &control, &now).unwrap(),
            75_001
        );
        assert_eq!(
            reserve_with(dir.path(), &now, 1, Policy::Legacy).unwrap_err(),
            refusal_for(&control, 75_001, 1, false).unwrap_err()
        );
        assert_eq!(
            reserve_with(dir.path(), &now, 1, Policy::SolveRerank).unwrap_err(),
            refusal_for_rerank(&control, 25_000, 1, false).unwrap_err()
        );
        assert_eq!(dir.used(), 75_001, "被拒绝不能留下预留");
    }

    #[test]
    fn rerank_reservations_are_ledger_rows_tagged_for_it() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = rerank_begin(&dir, &"说".repeat(1000)).expect("应通过");
        // 和旧功能一样：账本行、队列看得见、不算队列任务；只是标记不同
        assert_eq!(dir.row(RERANK_ROW), ("sent".to_owned(), 10000, 0));
        assert_eq!(dir.used(), 10000);
        let legacy: i64 = Connection::open(dir.path())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM ai_jobs WHERE prompt_version = 'legacy'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(legacy, 0, "AI 精选的行不能标成旧功能");
        let status = jobs::queue_status(dir.path()).unwrap();
        assert_eq!((status.running, status.queued), (0, 0));
        drop(permit);
    }

    #[test]
    fn rerank_has_its_own_allowance_and_ignores_what_the_queue_has_used() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        // 队列额度 10 万，后台整理已经用了 50 万：旧功能被拒，AI 精选照样能用自己的那份
        dir.control(BUDGET_100K);
        record_at(dir.path(), &now, "p", "m", 400_000, 100_000).unwrap();
        let error = begin(Some(dir.path()), "提示词")
            .err()
            .expect("旧功能应被拒");
        assert!(is_refusal(&error), "{error}");
        let permit = rerank_begin(&dir, "提示词").expect("AI 精选有自己的额度");
        drop(permit);
    }

    #[test]
    fn rerank_usage_is_counted_only_against_itself_but_everyone_sees_it() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        dir.control(BUDGET_100K);
        // 旧功能用了 29 万：不占 AI 精选的额度
        record_at(dir.path(), &now, "p", "m", 250_000, 40_000).unwrap();
        let first = reserve_with(dir.path(), &now, 5_000, Policy::SolveRerank);
        assert!(first.is_ok(), "{first:?}");
        // AI 精选自己的用量记进同一本账：队列和旧功能的「最近 24 小时已用」都含它
        assert_eq!(dir.used(), 295_000);
    }

    #[test]
    fn rerank_stops_at_its_own_daily_allowance_and_says_so() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        // 卡 34：AI 精选的上限 = min(30 万, 每天额度的一半)。这条测的是「30 万」这个上限本身，
        // 所以每天额度要给到 60 万（原来是 10 万，那样上限只有 5 万）；下面的断言没有改
        dir.control(BUDGET_600K);
        record_at_tagged(
            dir.path(),
            &now,
            "p",
            "m",
            200_000,
            95_000,
            SOLVE_RERANK_TAG,
        )
        .unwrap();
        // 29.5 万已经用了：再预留 5001 会超过 30 万
        let error = reserve_with(dir.path(), &now, 5_001, Policy::SolveRerank)
            .expect_err("超过自己的额度应拒绝");
        assert!(is_refusal(&error), "{error}");
        assert_eq!(
            error,
            "AI 额度：本次需预留约 5001 token，超过精选剩余额度 5000 token，按本地排序展示。"
        );
        // 刚好放得下（正好 30 万）的不拦
        assert!(reserve_with(dir.path(), &now, 5_000, Policy::SolveRerank).is_ok());
    }

    #[test]
    fn rerank_usage_older_than_a_day_is_forgotten() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        dir.control(BUDGET_100K);
        let long_ago = jobs::shift_db_time(&now, -25 * 3600).unwrap();
        record_at_tagged(
            dir.path(),
            &long_ago,
            "p",
            "m",
            295_000,
            0,
            SOLVE_RERANK_TAG,
        )
        .unwrap();
        // 25 小时前的 29.5 万不算：要是还算着，这次 1 万就超过上限了（每天额度 10 万，上限 5 万）
        assert!(reserve_with(dir.path(), &now, 10_000, Policy::SolveRerank).is_ok());
    }

    #[test]
    fn rerank_follows_the_pause_and_the_zero_budget_gates() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        // 每天额度是 0：Fox 还没开过 AI 额度，AI 精选也不能花钱
        let error = rerank_begin(&dir, "提示词").err().expect("额度 0 应拒绝");
        assert!(is_refusal(&error), "{error}");
        assert!(error.contains("按需 AI 额度当前为 0"), "{error}");
        assert_eq!(dir.used(), 0, "被拒绝不能留下预留");
        // 暂停
        dir.control(r#"{"dailyBudgetTokens":100000,"paused":true}"#);
        let error = rerank_begin(&dir, "提示词")
            .err()
            .expect("只有后台授权应拒绝");
        assert_eq!(error, policy::ZERO);
        dir.control(r#"{"paused":true,"onDemandDailyBudgetTokens":100000}"#);
        let paid = rerank_begin(&dir, "提示词").expect("普通暂停不影响按需");
        release_unbilled();
        drop(paid);
        dir.control(r#"{"pauseAllPaidAi":true,"onDemandDailyBudgetTokens":100000}"#);
        assert_eq!(rerank_begin(&dir, "提示词").err().unwrap(), policy::GLOBAL);
        // 全量整理不再为 AI 精选开启例外
        dir.control(&control_with_full_scan(0, false, &now, 300));
        assert!(rerank_begin(&dir, "提示词").is_err());
        assert_eq!(dir.used(), 0);
        // 全量整理 + 暂停：照样拦
        dir.control(&control_with_full_scan(0, true, &now, 300));
        assert!(rerank_begin(&dir, "提示词").is_err());
    }

    #[test]
    fn recording_settles_the_rerank_row_with_real_usage() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let _scope = dir.use_in_this_thread();
        let permit = solve_rerank(|| check_before_request(&"说".repeat(500))).expect("应通过");
        assert_eq!(dir.row(RERANK_ROW).0, "reserved");
        before_send().unwrap();
        assert_eq!(dir.row(RERANK_ROW).0, "sent");
        record_after_request("openai", "m", "p", "c", Some((2_800, 650))).unwrap();
        assert_eq!(dir.row(RERANK_ROW), ("succeeded".to_owned(), 2_800, 650));
        drop(permit);
        // 记完账之后凭证放掉，不会再改这一行
        assert_eq!(dir.row(RERANK_ROW), ("succeeded".to_owned(), 2_800, 650));
    }

    #[test]
    fn a_rerank_that_ends_without_recording_keeps_only_the_prompt_part() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let _scope = dir.use_in_this_thread();
        let prompt = "说".repeat(800);
        let permit = solve_rerank(|| check_before_request(&prompt)).expect("应通过");
        before_send().unwrap();
        drop(permit);
        assert_eq!(dir.row(RERANK_ROW), ("cancelled".to_owned(), 800, 0));
    }

    #[test]
    fn a_cancelled_rerank_reservation_is_replaced_by_a_row_with_the_same_tag() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let _scope = dir.use_in_this_thread();
        let permit = solve_rerank(|| check_before_request("提示词")).expect("应通过");
        before_send().unwrap();
        // 已发请求被取消后仍按原请求结算。
        Connection::open(dir.path())
            .unwrap()
            .execute(
                "UPDATE ai_spend_requests SET status = 'cancelled' WHERE usage_scope = 'solve-rerank'",
                [],
            )
            .unwrap();
        record_after_request("openai", "m", "p", "c", Some((1_000, 200))).unwrap();
        let rows: i64 = Connection::open(dir.path())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM ai_spend_requests WHERE usage_scope = 'solve-rerank' AND status = 'cancelled' AND input_tokens = 1000 AND output_tokens=200",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rows, 1, "取消后保留标记，原行替换用量");
        assert_eq!(dir.used(), 1200);
        drop(permit);
    }

    #[test]
    fn the_rerank_scope_ends_with_its_closure_even_when_it_panics() {
        assert!(!reranking());
        let nested = solve_rerank(|| solve_rerank(reranking));
        assert!(nested);
        assert!(!reranking(), "嵌套结束后要回到没在精选");
        let result = std::panic::catch_unwind(|| solve_rerank(|| panic!("出事了")));
        assert!(result.is_err());
        assert!(!reranking(), "panic 也不能让后面的旧功能请求被当成 AI 精选");
    }

    #[test]
    fn plain_requests_are_never_tagged_as_rerank() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = begin(Some(dir.path()), "提示词").expect("应通过");
        let rerank_rows: i64 = Connection::open(dir.path())
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM ai_spend_requests WHERE usage_scope = 'solve-rerank'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(rerank_rows, 0);
        drop(permit);
    }

    #[test]
    fn refusal_for_rerank_is_a_plain_table() {
        let control = |budget: u64, paused: bool| jobs::QueueControl {
            paused,
            daily_budget_tokens: budget,
            on_demand_daily_budget_tokens: budget,
            pause_all_paid_ai: paused,
            ..jobs::QueueControl::default()
        };
        // 卡 34：上限跟着每天额度走（最多 30 万、不超过每天额度的一半），原来表里「有额度」写的是 1，
        // 现在它的上限是 0；换成 60 万（上限正好 30 万）。每一行的期望结果都没有改
        const AMPLE: u64 = 600_000;
        assert!(refusal_for_rerank(&control(AMPLE, false), 0, 5_000, false).is_ok());
        assert!(refusal_for_rerank(&control(0, false), 0, 5_000, true).is_err());
        assert!(refusal_for_rerank(&control(0, false), 0, 5_000, false).is_err());
        assert!(refusal_for_rerank(&control(1, true), 0, 5_000, true).is_err());
        assert!(refusal_for_rerank(&control(AMPLE, false), 295_000, 5_000, false).is_ok());
        assert!(refusal_for_rerank(&control(AMPLE, false), 295_001, 5_000, false).is_err());
        assert!(refusal_for_rerank(&control(AMPLE, false), u64::MAX, 1, false).is_err());
    }

    // ───────────── 卡 34：AI 精选的额度跟着每天额度走 ─────────────

    fn control_of(budget: u64, paused: bool) -> jobs::QueueControl {
        jobs::QueueControl {
            paused,
            daily_budget_tokens: budget,
            on_demand_daily_budget_tokens: budget,
            pause_all_paid_ai: paused,
            ..jobs::QueueControl::default()
        }
    }

    #[test]
    fn the_rerank_cap_is_half_the_daily_budget_but_never_above_the_ceiling() {
        for (budget, expected) in [
            (1, 0),
            (2, 1),
            (99_999, 49_999),
            (100_000, 50_000),
            (100_001, 50_000),
            (599_999, 299_999),
            (600_000, 300_000),
            (600_001, 300_000),
            (10_000_000, 300_000),
            (u64::MAX, 300_000),
        ] {
            assert_eq!(
                rerank_cap(&control_of(budget, false), false),
                expected,
                "每天额度 {budget}"
            );
        }
        // 全量整理进行中（Fox 亲手开的）：每天额度是多少（包括 0）都按上限
        for budget in [0, 1, 100_000, 10_000_000] {
            assert_eq!(
                rerank_cap(&control_of(budget, false), true),
                SOLVE_RERANK_DAILY_TOKENS.min(budget / 2),
                "全量整理 + 每天额度 {budget}"
            );
        }
        assert_eq!(SOLVE_RERANK_DAILY_TOKENS, 300_000, "上限的上限不改");
    }

    #[test]
    fn rerank_edges_follow_the_effective_cap() {
        // （每天额度，有没有全量整理，有效上限）：用量 + 预计正好等于上限放行，再多 1 个拒绝
        for (budget, scan_open, cap) in [
            (0, true, 0_u64),
            (100_000, false, 50_000),
            (100_000, true, 50_000),
            (600_000, false, 300_000),
            (2_000_000, false, 300_000),
        ] {
            let control = control_of(budget, false);
            let label = format!("按需额度 {budget}，全量整理 {scan_open}，上限 {cap}");
            if cap == 0 {
                assert_eq!(
                    refusal_for_rerank(&control, 0, 1, scan_open).unwrap_err(),
                    policy::ZERO
                );
                continue;
            }
            assert!(
                refusal_for_rerank(&control, cap - 5_000, 5_000, scan_open).is_ok(),
                "{label}：已用 + 预计 == 上限应放行"
            );
            assert!(
                refusal_for_rerank(&control, cap - 5_000, 5_001, scan_open).is_err(),
                "{label}：多 1 个应拒绝"
            );
            assert!(
                refusal_for_rerank(&control, 0, cap, scan_open).is_ok(),
                "{label}"
            );
            assert!(
                refusal_for_rerank(&control, 0, cap + 1, scan_open).is_err(),
                "{label}"
            );
        }
    }

    #[test]
    fn rerank_zero_budget_and_pause_still_refuse_with_the_same_wording() {
        let zero = refusal_for_rerank(&control_of(0, false), 0, 1, false).unwrap_err();
        assert_eq!(zero, policy::ZERO);
        // 暂停照旧拒绝；全量整理也越不过暂停
        for scan_open in [false, true] {
            let paused =
                refusal_for_rerank(&control_of(100_000, true), 0, 1, scan_open).unwrap_err();
            assert_eq!(paused, policy::GLOBAL);
        }
        // 每天额度 1：一半取整是 0，没有任何空间（不是「还能用 30 万」）
        assert!(refusal_for_rerank(&control_of(1, false), 0, 1, false).is_err());
    }

    #[test]
    fn the_refusal_names_the_effective_cap_not_the_ceiling() {
        for (budget, scan_open, _historical_shown) in [
            (100_000, false, "5.0 万 token"),
            (40_000, false, "2.0 万 token"),
            (10_000, false, "5000 token"),
            (600_000, false, "30.0 万 token"),
            (2_000_000, false, "30.0 万 token"),
            (10_000_000, false, "非法设置"),
            (0, true, "0"),
        ] {
            let cap = policy::cap(budget);
            let error =
                refusal_for_rerank(&control_of(budget, false), cap, 1, scan_open).unwrap_err();
            assert!(
                if budget == 0 {
                    error == policy::ZERO
                } else if budget > 2_000_000 {
                    error == policy::UNCERTAIN
                } else if budget < 20_000 {
                    error == "AI 额度：旧按需额度不足 2 万 token，请到「设置 → 额度与自动整理」重新确认按需额度。"
                } else {
                    error == "AI 额度：本次需预留约 1 token，超过精选剩余额度 0 token，按本地排序展示。"
                },
                "每天额度 {budget}：{error}"
            );
            assert!(is_refusal(&error), "{error}");
        }
    }

    #[test]
    fn a_small_daily_budget_shrinks_rerank_through_reserve_with() {
        // 经过 reserve_with 的集成：10 万额度、AI 精选已经用了 4.5 万，这次预计 1 万 → 4.5 + 1 = 5.5 万，超过 5 万，拒绝
        let dir = Dir::new();
        let now = jobs::now_db_time();
        dir.control(BUDGET_100K);
        record_at_tagged(dir.path(), &now, "p", "m", 40_000, 5_000, SOLVE_RERANK_TAG).unwrap();
        let error = reserve_with(dir.path(), &now, 10_000, Policy::SolveRerank)
            .expect_err("4.5 万 + 1 万超过有效上限 5 万");
        assert!(is_refusal(&error), "{error}");
        assert_eq!(
            error,
            "AI 额度：本次需预留约 10000 token，超过精选剩余额度 5000 token，按本地排序展示。"
        );
        assert_eq!(dir.used(), 45_000, "被拒绝不能留下预留");
        // 4.5 万 + 5 千 = 5 万，正好放行；再多 1 个拒绝（刚放行的预留也算在用量里）
        assert!(reserve_with(dir.path(), &now, 5_000, Policy::SolveRerank).is_ok());
        assert!(reserve_with(dir.path(), &now, 1, Policy::SolveRerank).is_err());
        assert_eq!(dir.used(), 50_000);
    }

    #[test]
    fn a_full_scan_lifts_rerank_to_the_ceiling_even_with_a_small_daily_budget() {
        let dir = Dir::new();
        let now = jobs::now_db_time();
        // COST-01 取消原先 30 万例外，保留原样本并核对更严格的边界。
        dir.control(&control_with_full_scan(100_000, false, &now, 300));
        assert!(reserve_with(dir.path(), &now, 1, Policy::SolveRerank).is_err());
        jobs::set_on_demand_budget(&jobs::queue_control_path(dir.path()), 100000).unwrap();
        assert!(reserve_with(dir.path(), &now, 50_000, Policy::SolveRerank).is_ok());
        assert!(reserve_with(dir.path(), &now, 1, Policy::SolveRerank).is_err());
        record_at_tagged(dir.path(), &now, "p", "m", 250_000, 0, SOLVE_RERANK_TAG).unwrap();
        assert!(reserve_with(dir.path(), &now, 50_000, Policy::SolveRerank).is_err());
        let error = reserve_with(dir.path(), &now, 1, Policy::SolveRerank).unwrap_err();
        assert_eq!(error,"AI 额度：最近 24 小时按需已用 250000，已预留 50000。本次需预留约 1，会超过 100000 token 的上限，暂未发送。请稍后再试，或到「设置 → 额度与自动整理」调整按需额度。");
    }

    #[test]
    fn a_slow_failure_books_at_least_the_timeout_estimate() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = rerank_begin(&dir, &"说".repeat(1000)).expect("应通过");
        account_slow_failure(4096);
        drop(permit);
        // 这一笔 = max(1 万, 提示词估计 1000 + 输出上限 4096) = 1 万：提示词那部分 1000 + 补的 9000
        assert_eq!(dir.row(RERANK_ROW), ("cancelled".to_owned(), 10_000, 0));
        assert_eq!(dir.used(), 10_000);
        assert!(
            dir.row(RERANK_ROW).1 >= jobs::TIMEOUT_ATTEMPT_TOKEN_ESTIMATE,
            "不少于队列对超时的记法"
        );
    }

    #[test]
    fn a_slow_failure_with_a_long_prompt_is_booked_at_the_worst_case() {
        // 提示词估计 6500（AI 精选提示词的上限）：6500 + 输出上限 4096 = 10596，比 1 万多，按最坏情形记
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = rerank_begin(&dir, &"说".repeat(6_500)).expect("应通过");
        account_slow_failure(4096);
        drop(permit);
        assert_eq!(dir.row(RERANK_ROW), ("cancelled".to_owned(), 10_596, 0));
    }

    #[test]
    fn a_slow_failure_without_an_output_limit_is_neither_topped_up_nor_reduced_past_the_floor() {
        // 没有输出上限（传 0）：提示词估计超过 1 万就是提示词估计，一分不补，也不会比它少
        let dir = Dir::new();
        dir.control(BUDGET_600K);
        let permit = rerank_begin(&dir, &"说".repeat(12_000)).expect("应通过");
        account_slow_failure(0);
        drop(permit);
        assert_eq!(dir.row(RERANK_ROW), ("cancelled".to_owned(), 12_000, 0));
        // 提示词估计不到 1 万：补到 1 万
        let permit = rerank_begin(&dir, &"说".repeat(1_000)).expect("应通过");
        account_slow_failure(0);
        drop(permit);
        assert_eq!(dir.row(RERANK_ROW), ("cancelled".to_owned(), 10_000, 0));
    }

    #[test]
    fn a_slow_failure_is_never_refunded_and_keeps_the_earlier_attempts() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = rerank_begin(&dir, &"说".repeat(1000)).expect("应通过");
        account_failed_attempt(); // 更早失败但可能计费的一次：提示词估计 1000
        account_slow_failure(4096); // 最后这一次等了很久才失败：这一次至少 1 万，补 9000
        release_unbilled(); // 这次可能已经计费，退不了
        drop(permit);
        assert_eq!(
            dir.row(RERANK_ROW),
            ("cancelled".to_owned(), 11_000, 0),
            "更早那次 1000 + 这一次 max(1 万, 1000 + 4096)"
        );
    }

    #[test]
    fn a_slow_failure_without_a_reservation_does_nothing() {
        // 探测（不看额度、没有预留行）：没有账可补，不能 panic，也不能把状态带给下一次请求
        let dir = Dir::new();
        let permit = probe(|| begin(Some(dir.path()), "测试连接")).expect("探测不看额度");
        account_slow_failure(4096);
        drop(permit);
        assert_eq!(dir.used(), 0);
        dir.control(BUDGET_100K);
        let permit = rerank_begin(&dir, &"说".repeat(1000)).expect("应通过");
        release_unbilled();
        drop(permit);
        assert_eq!(
            dir.used(),
            0,
            "上一次的补账和「可能计费」标记不能带进下一次"
        );
    }

    #[test]
    fn the_slow_failure_top_up_does_not_leak_into_the_next_request() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        let permit = rerank_begin(&dir, &"说".repeat(1000)).expect("应通过");
        account_slow_failure(4096);
        drop(permit);
        assert_eq!(dir.used(), 10_000);
        let permit = rerank_begin(&dir, &"说".repeat(1000)).expect("应通过");
        release_unbilled(); // 这一次被服务商直接拒绝：整笔退回，不能带着上一次补的 9000
        drop(permit);
        assert_eq!(dir.used(), 10_000);
    }

    // ───────────── 卡 37：提示正文换成现在的叫法（前缀和判断逻辑一个字没动） ─────────────

    /// 旧叫法：卡 37 之后，每一条额度拒绝提示的正文里都不该再出现。
    const OLD_WORDING: [&str; 10] = [
        "工具箱",
        "AI 自动整理",
        "AI 额度",
        "全量整理",
        "不限额",
        "标签网络",
        "整批解析",
        "AI 搜索",
        "旧版",
        "闸门",
    ];

    /// 是额度拒绝（前缀没换、`is_refusal` 认得），正文里没有旧叫法。
    fn assert_refusal_with_current_names(message: &str) {
        assert!(is_refusal(message), "{message}");
        let body = message
            .strip_prefix(REFUSAL_PREFIX)
            .expect("前缀不能换，不然前端和找方案认不出额度拒绝");
        let body = body.replace("按需 AI 额度", "按需额度");
        for old in OLD_WORDING {
            assert!(!body.contains(old), "还在说旧叫法「{old}」：{message}");
        }
    }

    #[test]
    fn the_prefix_stays_and_the_daily_refusals_use_the_current_names() {
        assert_eq!(
            REFUSAL_PREFIX, "AI 额度：",
            "前缀不换：前端和「找方案」靠它认额度拒绝"
        );
        let ordinary = jobs::QueueControl {
            paused: true,
            ..control_of(100_000, false)
        };
        let paused = refusal_for(&ordinary, 0, 1, false).unwrap_err();
        assert_eq!(
            paused,
            format!("{REFUSAL_PREFIX}后台自动整理当前是暂停状态。要继续后台整理，请到「设置 → 额度与自动整理」点「继续整理」。")
        );
        let zero = refusal_for(&control_of(0, false), 0, 1, false).unwrap_err();
        assert_eq!(
            zero,
            format!("{REFUSAL_PREFIX}每天自动整理额度是 0，后台整理未开启。要开启请到「设置 → 额度与自动整理」设置每天额度，或点「现在整理」。")
        );
        // 24 小时已经用了 13 万，这一次预计 4000，每天额度 10 万
        let over = refusal_for(&control_of(100_000, false), 130_000, 4_000, false).unwrap_err();
        assert_eq!(
            over,
            format!("{REFUSAL_PREFIX}最近 24 小时已经用了约 13.0 万 token（整理现有收藏用的不算），这一次预计还要约 4000 token，会超过每天 10.0 万 token 的额度，所以没有发请求。过一阵额度恢复后再试，或到「设置 → 额度与自动整理」里调高每天额度；想马上整理完，可以点「现在整理」。")
        );
        for message in [&paused, &zero, &over] {
            assert_refusal_with_current_names(message);
        }
        // 全量整理不豁免旧功能：仍按额度和暂停状态检查，拒绝文案保持一致。
        assert_eq!(
            refusal_for(&control_of(0, false), 0, 1, true).unwrap_err(),
            zero
        );
        assert_eq!(
            refusal_for(&control_of(100_000, false), 130_000, 4_000, true).unwrap_err(),
            over
        );
        assert_eq!(refusal_for(&ordinary, 0, 1, true).unwrap_err(), paused);
    }

    #[test]
    fn the_rerank_refusals_use_the_current_names_too() {
        let zero = refusal_for_rerank(&control_of(0, false), 0, 1, false).unwrap_err();
        assert_eq!(zero, policy::ZERO);
        let paused = refusal_for_rerank(&control_of(100_000, true), 0, 1, false).unwrap_err();
        assert_eq!(paused, policy::GLOBAL);
        // 每天额度 10 万，AI 精选的有效上限 5 万，已经用了 4.5 万，这一次预计 1 万
        let over =
            refusal_for_rerank(&control_of(100_000, false), 45_000, 10_000, false).unwrap_err();
        assert_eq!(
            over,
            "AI 额度：本次需预留约 10000 token，超过精选剩余额度 5000 token，按本地排序展示。"
        );
        for message in [&zero, &paused, &over] {
            assert_refusal_with_current_names(message);
        }
    }

    #[test]
    fn the_no_account_refusal_says_ai_features_not_old_version() {
        let dir = Dir::new();
        dir.control(BUDGET_100K);
        Connection::open(dir.path())
            .unwrap()
            .execute("DELETE FROM github_accounts", [])
            .unwrap();
        let error = begin(Some(dir.path()), "提示词")
            .err()
            .expect("没有账号应拒绝");
        assert_eq!(
            error,
            format!("{REFUSAL_PREFIX}还没有连接 GitHub 账号，用量没法记账，所以 AI 功能先不能用。")
        );
        assert_refusal_with_current_names(&error);
    }

    #[test]
    fn the_guard_not_installed_refusal_wording_is_plain() {
        // 正式运行时没装上额度检查会走到这一句，单元测试里 `begin` 对「没装」放行，所以读源码确认。
        // 只看测试模块之前的正式代码；分隔符用 concat! 拼出来，免得这条测试自己把自己写进被检查的文字里。
        let source = include_str!("spend_guard.rs");
        let production = source
            .split(concat!("#[cfg(test)]\n", "mod tests {"))
            .next()
            .unwrap_or(source);
        assert!(production.contains(
            "{REFUSAL_PREFIX}每天额度的检查还没有准备好，AI 功能先不能用。重新打开应用再试。"
        ));
    }
}
