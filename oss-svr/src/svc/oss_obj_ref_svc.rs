use crate::svc::OssObjSvc;
use robotech::macros::svc;

#[svc]
pub struct OssObjRefSvc;
impl OssObjRefSvc {
    /// # 删除对象引用及对象
    ///
    /// 根据提供的ID删除数据库中的相应记录，并删除对应的对象，如果对象没有其他引用则会顺利删除，否则不做任何事
    ///
    /// ## 参数
    /// * `id` - 要删除的记录的ID
    /// * `current_user_id` - 当前用户ID
    /// * `db` - 数据库连接，如果未提供则使用全局数据库连接
    ///
    /// ## 返回值
    /// * `Ok(Ro<Vo>)` - 删除成功，返回封装了Vo的Ro对象
    /// * `Err(SvcError)` - 删除引用、统计引用数或删除物理对象时发生真实错误
    ///
    /// ## 为什么先数引用，而不是「删对象失败就当被引用」
    ///
    /// 原来的写法先删引用、再删对象，靠 `del_with_file` 撞外键判断「还有别的引用」。
    /// 在 PostgreSQL 里外键冲突会让**整个事务进入 aborted 状态**：后续语句全部失败，
    /// 宏收尾的 `commit_transaction` 也会失败并回滚全部改动。外层只 `warn` 再返回
    /// `Ok`，于是调用方收到「删除成功」，库里的引用行却还在 —— 假成功。
    ///
    /// 现在改成精确判断：删引用前先数指向该对象的引用条数，只有「删掉这条后归零」
    /// 才删物理对象。真要删对象时若失败，是磁盘/DB 错误，必须向上返回，不再吞掉。
    #[db_unwrap(transaction_required)]
    #[log_call]
    pub async fn del_with_obj<C>(
        id: U64,
        #[skip_log] db: Option<&C>,
    ) -> Result<Ro<OssObjRefVo>, SvcError>
    where
        C: ConnectionTrait,
    {
        // 先拿引用详情（含 obj_id），此时引用还没删；同时数出对象当前的引用条数。
        // 两者必须在同一个连接/事务里，保证「数出来的条数」与「接下来删的引用」一致。
        let current = Self::get_ex_by_id(id, Some(db)).await?;
        let obj_id = current.extra.as_ref().map(|vo| vo.obj_id);
        let ref_count = match obj_id {
            Some(obj_id) => OssObjRefDao::count_by_obj_id(obj_id, db).await?,
            None => U64::from(0u64),
        };

        let ro = Self::del_by_id(id, Some(db)).await?;

        // 只有「删掉这条引用后再无引用」才删物理对象与对象行。
        // 这里的对象一定没有别的引用指向，删除不会再撞外键，事务不会进入 aborted。
        if ref_count == U64::from(1u64)
            && let Some(obj_id) = obj_id
        {
            OssObjSvc::del_with_file(obj_id, Some(db)).await?;
        }
        Ok(ro)
    }

    /// # 根据bucket_id删除对象引用记录
    ///
    /// 根据提供的bucket_id从数据库中删除相应的记录
    ///
    /// ## 参数
    /// * `bucket_id` - 要删除符合bucket_id为此值的所有记录
    /// * `db` - 数据库连接，如果未提供则使用全局数据库连接
    ///
    /// ## 返回值
    /// * `Ok(Ro<Vec<OssObjRefVo>>)` - 删除成功，返回封装了Vo的Ro对象
    /// * `Err(SvcError)` - 删除失败，可能是数据库错误
    #[db_unwrap(transaction_required)]
    #[log_call]
    pub async fn del_by_bucket_id<C>(
        bucket_id: U64,
        #[skip_log] db: Option<&C>,
    ) -> Result<Ro<()>, SvcError>
    where
        C: ConnectionTrait,
    {
        let query_dto = OssObjRefQueryDto::builder().bucket_id(bucket_id).build();
        Self::del_by_query_dto(query_dto, Some(db)).await
    }
}
