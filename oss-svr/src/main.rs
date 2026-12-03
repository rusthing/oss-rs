use anyhow::anyhow;
use config::Value;
use oss_svr::config::{AppConfig, setup_oss_config, validate_app_config};
use oss_svr::wkr::setup_orphan_clean_wkr;
use robotech::app::setup_id_worker;
use robotech::db::setup_db_conn;
use robotech::macros::{bootstrap, db_migrate, log_call};
use robotech::redis::setup_redis_conn;
use robotech::web::setup_web_server;
use std::collections::HashMap;
use std::sync::Arc;

bootstrap!(AppConfig);

/// # 初始化或更新应用配置
#[log_call]
async fn setup(
    app_config: &Arc<AppConfig>,
    changed: &Option<HashMap<String, Value>>,
    port: Option<u16>,
    old_pid: Option<u32>,
) -> Result<(), anyhow::Error> {
    // 运行环境先校验再碰数据库：profile 拼错会让「是否免登录」走向不可预期的分支，
    // 必须在监听端口前让进程起不来。
    validate_app_config(app_config.as_ref()).map_err(|error| anyhow!(error))?;
    oss_svr::config::set_app_profile(app_config.profile.as_deref());

    let db_url = app_config.db.get_url();
    db_migrate!(db_url);

    setup_id_worker(app_config.id_worker.clone(), changed).await?;
    setup_oss_config(app_config.oss.clone(), changed);
    setup_db_conn(app_config.db.clone(), changed).await?;

    // Redis 只服务 jobx 执行器订阅 Stream；本地单机没配就跳过，业务链路不依赖它。
    if let Some(redis_config) = app_config.redis.clone() {
        setup_redis_conn(redis_config, changed).await?;
    }

    setup_web_server(app_config.web.clone(), port, old_pid, changed).await?;

    // 孤儿对象清理是**默认就注册**的能力；缺 [api.jobx] / [redis] 时只 warn 跳过。
    // 放在监听端口之后：注册要连 jobx 与 Redis，不该让「调度器没起」拖慢甚至挡住启动。
    setup_orphan_clean_wkr(&app_config.oss_clean_job, &app_config.api, changed).await?;

    Ok(())
}
