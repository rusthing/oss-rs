//! # 周期任务的执行侧
//!
//! oss 里交给 jobx 调度、需要写库+删文件的只有一类：**孤儿对象清理**（[`orphan_wkr`]）。
//!
//! 为什么不能进程内 `tokio::spawn`：多副本下每个副本都会跑，同一批孤行被两个副本同时
//! 删会互相报「记录不存在」；用 Redis 锁兜底又会在锁 TTL 与执行耗时之间留空窗。
//! jobx 用 Redis Stream 消费者组保证「一轮只有一个副本取走」，执行结果有记录、
//! 崩溃后 `XAUTOCLAIM` 认领，业务侧不需要再加锁。
//!
//! 进程内**没有**调度器：由 jobx 计划驱动，进程只提供执行器与 handler。

pub mod orphan_wkr;

pub use orphan_wkr::setup_orphan_clean_wkr;
