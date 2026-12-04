use crate::dao::OssObjRefDao;
use crate::svc::OssObjRefSvc;
use crate::svc::OssObjSvc;
use robotech::macros::svc;
use sea_orm::DatabaseTransaction;
use tracing::warn;

#[svc]
pub struct OssBucketSvc;

impl OssBucketSvc {
    /// # 级联删除记录
    ///
    /// 删桶，并级联删掉该桶下的全部引用；引用删完后不再被任何引用使用的物理对象，
    /// 连行带文件一起清掉。
    ///
    /// ## 参数
    /// * `id` - 要删除的记录的ID
    /// * `current_user_id` - 当前操作用户ID
    /// * `db` - 数据库连接，如果未提供则使用全局数据库连接
    ///
    /// ## 返回值
    /// * `Ok(Ro<Vo>)` - 删除成功，返回封装了Vo的Ro对象
    /// * `Err(SvcError)` - 删除失败，可能因为记录不存在或其他数据库错误
    ///
    /// ## 为什么不再调用 `delete_orphaned`
    ///
    /// 旧实现在 `del_cascade` 的事务里调 `OssObjSvc::delete_orphaned`，那是**全库、
    /// 无宽限期**的清理：`oss_obj` 表没有 bucket 列，它会把其它桶「占位行已提交、
    /// 引用还没建」的在传对象一并删掉；而 `del_with_file` 的 `fs::remove_file`
    /// 同步跑在事务内，任一文件删除失败就让整个事务回滚 —— 文件已经删了，
    /// 对象行却被回滚回来，留下指向空文件的行。
    ///
    /// 现在分两段，与上传的「短事务 + 无事务落盘」同一套边界：
    /// 1. **短事务**：收集本桶引用指向的对象 ID → 删本桶引用 → 删桶行，然后提交；
    /// 2. **事务提交后**：逐个数这些对象是否还被别的引用使用，仅归零者删行 + 删文件。
    ///
    /// 第二段每个对象一次独立事务，单条失败只告警，留待周期清理任务兜底，
    /// 不会把已经提交的第一段拖回滚；也不会碰到与本桶无关的在传对象。
    #[log_call]
    pub async fn del_cascade<C>(
        id: U64,
        #[skip_log] db: Option<&C>,
    ) -> Result<Ro<OssBucketVo>, SvcError>
    where
        C: ConnectionTrait,
    {
        // 第一段：收集候选与删引用、删桶必须在同一个 db（事务）里，
        // 保证「收集到的候选」与「删掉的引用」是同一份快照。
        let (ro, candidate_obj_ids) = if let Some(db) = db {
            let ids = OssObjRefDao::list_obj_ids_by_bucket(id, db).await?;
            OssObjRefSvc::del_by_bucket_id(id, Some(db)).await?;
            let ro = Self::del_by_id(id, Some(db)).await?;
            (ro, ids)
        } else {
            let db_conn = robotech::db::get_db_conn()?;
            let tx = begin_transaction(db_conn.as_ref()).await?;
            let ids = OssObjRefDao::list_obj_ids_by_bucket(id, &tx).await?;
            OssObjRefSvc::del_by_bucket_id(id, Some(&tx)).await?;
            let ro = Self::del_by_id(id, Some(&tx)).await?;
            commit_transaction(tx).await?;
            (ro, ids)
        };

        // 第二段：第一段已提交，这里不再持有外层事务。
        // 文件 I/O 与删对象行都在各自独立的小事务里进行，任何一条失败都不回滚第一段。
        let pool = robotech::db::get_db_conn()?;
        for obj_id in candidate_obj_ids {
            match OssObjRefDao::count_by_obj_id(obj_id, pool.as_ref()).await {
                Ok(count) if count.0 == 0 => {
                    // 无引用才删；传 None 让 del_with_file 自己开独立事务。
                    if let Err(error) =
                        OssObjSvc::del_with_file::<DatabaseTransaction>(obj_id, None).await
                    {
                        warn!("级联删除清理对象 {obj_id} 失败，留待周期清理：{error}");
                    }
                }
                Ok(_) => {} // 仍被其它桶引用，保留物理对象
                Err(error) => {
                    warn!("级联删除统计对象 {obj_id} 的引用数失败，留待周期清理：{error}");
                }
            }
        }

        Ok(ro)
    }
}
