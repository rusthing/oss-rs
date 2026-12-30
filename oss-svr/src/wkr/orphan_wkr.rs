//! # 孤儿对象清理（jobx 计划任务）
//!
//! `oss_obj` 里会攒下两种「没有引用」的行，都与去重（秒传）有关：
//!
//! 1. **去重竞态**：两个并发上传同一份内容，都查不到对方，各自落盘；后完成的那个发现
//!    对象已存在，删掉自己的文件、把引用改指向对方 —— 它自己那行 `oss_obj` 从此没人引用；
//! 2. **唯一 `(size, hash)` 约束的输家**：同一时刻两条 `completed = true` 的回写撞约束，
//!    失败那条的对象行留下来（文件仍在，但没人指向它）。
//!
//! 这些行不清就一直涨，撑的是行数与扫描窗口。清理口径见
//! [`OssObjSvc::cleanup_orphaned`]：**只清足够旧的一页**，带 `min-age` 宽限与单轮批量上限。
//!
//! ## 注册方式与 syn / dtw / alarm 一致
//!
//! - 只注册**一个**计划，handler 每次调用 `OssObjSvc::cleanup_orphaned`；
//! - 注册是幂等的：`job.add` 撞唯一键就按名字回查并补齐分组；
//! - 缺 `[api.jobx]` / `[redis]` 时只 `warn!` 跳过，不让服务起不来 ——
//!   本地单机、联调环境没有这两样，而上传下载的主链路完全不依赖调度器；
//! - 热更新只换执行器配置，不重复订阅 Stream、不重复注册计划。
//!
//! ## 手工兜底
//!
//! 清理能力本身是 svc 方法（[`OssObjSvc::cleanup_orphaned`] / [`OssObjSvc::delete_orphaned`]），
//! 但**没有任何 HTTP 路由**暴露它（`oss_obj_router` 只注册了 `crud`）：孤儿行只能等下一轮
//! 计划任务回收。不要按注释里的路径去找接口——没有这个端点，排障时白跑一趟。

use async_trait::async_trait;
use jobx_api::vo::JobxTaskVo;
use jobx_api_client::{get_jobx_api_client, setup_jobx_api_client};
use jobx_wkr::{
    JobxExecutorConfig, JobxJobConfig, JobxTaskHandler, ensure_existing_job_group,
    ensure_job_group, init_jobx_executor, set_jobx_executor_config,
};
use robotech::api::RO_CODE_WARNING_DUPLICATE_KEY;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::time::Duration;
use tracing::{error, info, warn};

use crate::config::OssCleanJobConfig;
use crate::svc::OssObjSvc;

/// 宽限期（毫秒）。注册时写入，热更新时覆盖，handler 每次执行读一次
static MIN_AGE_MS: AtomicI64 = AtomicI64::new(10 * 60 * 1000);

/// 单轮最多删多少行
static BATCH_SIZE: AtomicU32 = AtomicU32::new(500);

struct OrphanCleanHandler;

#[async_trait]
impl JobxTaskHandler for OrphanCleanHandler {
    async fn handle(&self, _task: &JobxTaskVo) -> anyhow::Result<String> {
        let min_age_ms = MIN_AGE_MS.load(Ordering::Relaxed);
        let batch = BATCH_SIZE.load(Ordering::Relaxed);
        let db_conn = robotech::db::get_db_conn()?;
        let ro = OssObjSvc::cleanup_orphaned(min_age_ms, batch, Some(db_conn.as_ref())).await?;
        // 结果串会落进 jobx_task.result，排障时能直接看到「这轮删了几条」
        Ok(ro.msg)
    }
}

/// # 注册孤儿对象清理计划（启动时调用）
///
/// `changed` 为 `None` 时起执行器 + 注册计划；`Some` 时只换执行器配置与宽限/批量。
pub async fn setup_orphan_clean_wkr(
    cfg: &OssCleanJobConfig,
    apis: &HashMap<String, robotech::api_client::ApiClientConfig>,
    changed: &Option<HashMap<String, config::Value>>,
) -> anyhow::Result<()> {
    if !cfg.enabled {
        info!("[oss-clean-job] enabled=false，不注册孤儿对象清理（孤儿行不会被自动回收）");
        return Ok(());
    }
    // 环境里没有 jobx（本地单机 / 联调）不是配置写错：跳过即可
    if !apis.contains_key("jobx") {
        warn!(
            "没有 [api.jobx] 客户端配置，跳过孤儿对象清理注册：\
             oss_obj 的孤儿行不会被自动回收（也没有手工 HTTP 入口）"
        );
        return Ok(());
    }
    // 配置本身的问题（间隔、批大小写错）在连 jobx 之前就查出来
    let exec = executor_config(cfg)?;
    let job = job_config(cfg)?;
    let min_age_ms = parse_duration_ms(&cfg.min_age_duration, "min-age-duration")?;

    // 宽限与批量热更新也要立刻生效：先写入，再决定要不要重新注册
    MIN_AGE_MS.store(min_age_ms, Ordering::Relaxed);
    BATCH_SIZE.store(cfg.batch_size, Ordering::Relaxed);

    if changed.is_some() {
        set_jobx_executor_config(exec);
        info!(
            "孤儿对象清理任务的执行器配置已更新: executor={}, min-age={}, batch-size={}",
            cfg.executor_code, cfg.min_age_duration, cfg.batch_size
        );
        return Ok(());
    }

    setup_jobx_api_client(apis.clone(), changed).await?;

    // 从这一步开始都是「对端/中间件」的问题：jobx 没起、Redis 连不上、分组建不了。
    // 记一条 error 就继续 —— 上传下载不依赖调度器，不该被它拖死。
    if let Err(e) = register(cfg, exec, job).await {
        error!(
            "孤儿对象清理未注册，本次启动不自动清理（上传下载不受影响，\
             孤儿行留到下次注册成功后回收）：{e:#}"
        );
    }
    Ok(())
}

/// 起执行器 + 建分组 + 注册计划。容忍「已存在」，其余一律返回错误由调用方降级
async fn register(
    cfg: &OssCleanJobConfig,
    exec: JobxExecutorConfig,
    job: JobxJobConfig,
) -> anyhow::Result<()> {
    init_jobx_executor(exec, Arc::new(OrphanCleanHandler)).await?;

    let group_id = ensure_job_group(&cfg.group_name, Some("OSS 对象存储服务的周期任务")).await?;
    let client = get_jobx_api_client()?;
    let mut add_dto: jobx_api::dto::JobxJobAddDto = job.into();
    add_dto.group_id = Some(Some(robotech::api::U64::from(group_id)));

    match client.job.add(&add_dto).await {
        Ok(ro) if ro.is_ok() => info!(
            "孤儿对象清理计划已注册: name={}, executor={}, interval={}, min-age={}, batch-size={}, group={}",
            cfg.name,
            cfg.executor_code,
            cfg.interval_duration,
            cfg.min_age_duration,
            cfg.batch_size,
            cfg.group_name
        ),
        Ok(ro) if ro.is_warn_code(RO_CODE_WARNING_DUPLICATE_KEY) => {
            ensure_existing_job_group(&cfg.name, group_id).await?;
            info!(
                "孤儿对象清理计划已存在，分组已确认: name={}, group={}",
                cfg.name, cfg.group_name
            );
        }
        Ok(ro) => anyhow::bail!("jobx 拒绝了计划: {ro:?}"),
        Err(e) => anyhow::bail!("调用 jobx 失败: {e:?}"),
    }

    Ok(())
}

/// 执行器配置。`executor_key` 等走 jobx-wkr 的默认值，与 jobx-svr 服务端保持一致
fn executor_config(cfg: &OssCleanJobConfig) -> anyhow::Result<JobxExecutorConfig> {
    if cfg.executor_code.trim().is_empty() {
        anyhow::bail!("[oss-clean-job] executor-code 不能为空");
    }
    Ok(JobxExecutorConfig::builder()
        .executor_code(cfg.executor_code.clone())
        .build())
}

/// 计划配置。间隔与保留时长都用 humantime 串，与 oss 其它配置一致
fn job_config(cfg: &OssCleanJobConfig) -> anyhow::Result<JobxJobConfig> {
    if cfg.batch_size == 0 {
        anyhow::bail!("[oss-clean-job] batch-size 必须 ≥ 1");
    }
    if parse_duration_ms(&cfg.min_age_duration, "min-age-duration")? <= 0 {
        // 0 宽限等于「刚建的对象也可以马上被当成孤儿」：上传还在写文件时清理就可能删掉它
        anyhow::bail!("[oss-clean-job] min-age-duration 必须大于 0（文件删错不可逆）");
    }

    let interval = humantime::parse_duration(&cfg.interval_duration)
        .map_err(|e| anyhow::anyhow!("[oss-clean-job] interval-duration 不合法: {e}"))?;
    if interval < Duration::from_secs(60) {
        anyhow::bail!("[oss-clean-job] interval-duration 不能小于 1m");
    }
    let expire = humantime::parse_duration(&cfg.task_expire_duration)
        .map_err(|e| anyhow::anyhow!("[oss-clean-job] task-expire-duration 不合法: {e}"))?;
    if expire <= interval {
        // 保留时长比周期还短，任务刚建完就被清理，执行历史全丢
        warn!(
            "[oss-clean-job] task-expire-duration({}) 不大于 interval({})，执行历史会被很快清理",
            cfg.task_expire_duration, cfg.interval_duration
        );
    }

    Ok(JobxJobConfig::builder()
        .name(cfg.name.clone())
        .executor_code(cfg.executor_code.clone())
        .interval_duration(Some(interval))
        .task_expire_duration(Some(expire))
        // 清理只要「现在执行一次」，不需要提前分派预热
        .assign_lead_ms(Some(0))
        .remark(cfg.remark.clone())
        .build())
}

/// 把 humantime 串解析成毫秒，并拦住超出 i64 的荒谬值
fn parse_duration_ms(raw: &str, field: &str) -> anyhow::Result<i64> {
    let duration = humantime::parse_duration(raw)
        .map_err(|e| anyhow::anyhow!("[oss-clean-job] {field} 不合法: {e}"))?;
    i64::try_from(duration.as_millis())
        .map_err(|_| anyhow::anyhow!("[oss-clean-job] {field}={raw} 超出可表示范围"))
}
