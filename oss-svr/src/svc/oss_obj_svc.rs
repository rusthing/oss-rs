use robotech::macros::svc;
use std::io;
use tokio::fs;
use tracing::warn;
use wheel_rs::time_utils::now_ms;

#[svc]
pub struct OssObjSvc;

impl OssObjSvc {
    /// # 删除记录及文件
    ///
    /// 先删数据库行并提交，再删物理文件。顺序不可颠倒：文件与 DB 无法放在同一
    /// 事务里，若「先删文件、后提交」，提交失败/回滚后就会留下「行还在、文件没了」
    /// 的空指向，所有引用该对象的下载全部 404，且无法恢复。反过来「行先删、文件
    /// 后删」最坏只留一个没有任何行指向的孤儿文件，周期清理也能靠磁盘扫描兜底。
    ///
    /// 文件删除用 `tokio::fs` 而非 `std::fs`：清理一页 500 条时同步 I/O 会连续
    /// 阻塞 tokio worker，拖垮同 worker 上的其它请求。
    ///
    /// ## 参数
    /// * `id` - 要删除的记录的ID
    /// * `db` - 数据库连接/事务；**传入的事务由调用方提交**，本方法在其内删行，
    ///   文件删除仍安排在「本方法返回后」——因此调用方若传事务，需自行保证
    ///   提交成功后再认为文件已被安全清理（孤儿文件不会造成错误指向）。
    ///
    /// ## 返回值
    /// * `Ok(Ro<Vo>)` - 删除成功，返回封装了Vo的Ro对象
    /// * `Err(SvcError)` - 删行失败，或文件删除遇到非 NotFound 的真实错误
    #[log_call]
    pub async fn del_with_file<C>(
        id: U64,
        #[skip_log] db: Option<&C>,
    ) -> Result<Ro<OssObjVo>, SvcError>
    where
        C: ConnectionTrait,
    {
        // 第一段：删行。传了 db（可能是调用方事务）就直接在其中删；
        // 没传则用全局连接开一个只包住「删行」的短事务，提交后才进入文件删除。
        // commit 之后再删文件，最坏只是留下孤儿文件，不会出现「行在、文件丢」。
        let ro = if let Some(db) = db {
            Self::del_by_id(id, Some(db)).await?
        } else {
            let db_conn = robotech::db::get_db_conn()?;
            let tx = begin_transaction(db_conn.as_ref()).await?;
            let ro = Self::del_by_id(id, Some(&tx)).await?;
            commit_transaction(tx).await?;
            ro
        };

        // 第二段：删行已定稿，现在删文件（异步、不阻塞 worker）。
        // NotFound 是幂等成功的正常情况；其它 IO 错误如实上报，但此时 DB 行
        // 已删，调用方看到的 Err 只代表「文件没删掉」，不会再让行复活。
        if let Some(extra) = ro.extra.clone() {
            let path = extra.path;
            if let Err(e) = fs::remove_file(&path).await {
                match e.kind() {
                    io::ErrorKind::NotFound => {
                        warn!("删除文件时发现路径不正确或文件不存在：{path}");
                    }
                    _ => return Err(SvcError::Io(e)),
                }
            }
        }
        Ok(ro)
    }

    /// # 删除孤立数据（手工兜底入口）
    ///
    /// 删除那些在 `oss_obj_ref` 表中没有关联记录的 `oss_obj` 记录（已过滤
    /// `completed = true`，不会碰在传占位行）。
    ///
    /// 与旧实现的区别：不再把整批包在一个事务里循环同步删文件。原来任一条
    /// 删文件失败都会回滚整个事务，让已 unlink 的文件对应的行全部复活；
    /// 现在每条走独立的「删行 + 提交 + 删文件」（[`Self::del_with_file`]），
    /// 单条失败只告警、留待下一轮，不影响其它记录。
    ///
    /// ## 参数
    /// * `db` - 数据库连接，如果未提供则使用全局数据库连接
    ///
    /// ## 返回值
    /// * `Ok(Ro<String>)` - 删除成功，正文带实际删掉的条数
    /// * `Err(SvcError)` - 查询阶段失败（记录本身读取不了）
    #[db_unwrap]
    #[log_call]
    pub async fn delete_orphaned<C>(#[skip_log] db: Option<&C>) -> Result<Ro<()>, SvcError>
    where
        C: ConnectionTrait,
    {
        let result = OssObjDao::find_orphaned(db).await?;
        let mut deleted: u64 = 0;
        for item in result {
            match Self::del_with_file::<sea_orm::DatabaseTransaction>(item.id.into(), None).await {
                Ok(_) => deleted += 1,
                Err(error) => warn!("清理孤立对象 {} 失败，留待下一轮：{error}", item.id),
            }
        }

        Ok(Ro::success(format!("删除孤立数据成功，共 {deleted} 条")))
    }

    /// # 分批清理孤立对象（周期任务入口）
    ///
    /// 与 [`Self::delete_orphaned`] 的区别是**只清足够旧的一页**：
    ///
    /// * **只清 `completed = true` 的行**（见 `OssObjDao::find_orphaned_before`）。
    ///   `completed = false` 是「占位行已提交、字节流还在写」的在传状态，其时长取决于
    ///   网速与文件大小，固定宽限期盖不住慢上传；删掉正在写的文件不可逆。
    ///   上传失败的占位行与已写文件由上传路径当场收尾删除，不靠这里兜底。
    /// * `create_ms >= now - min_age_ms` 的行也不动：completed=true 却无引用多为去重
    ///   竞态残留，再留一段宽限避开「刚提交、引用还没建」的极短窗口。
    /// * 单轮最多 `batch` 行，按 `create_ms` 升序取最老的。首次启用可能积压大量历史行，
    ///   一次删完会长时间持锁、把 WAL 打爆。
    ///
    /// **不开事务**：每行是一次独立的「删行 + 删文件」，让每条的提交彼此独立。
    /// 一整批包在一个事务里，等于让 500 次文件删除都压在同一个连接与锁上，
    /// 中途失败还会把已经删掉的文件对应的行全部回滚回来（文件没了、行还在）。
    ///
    /// ## 参数
    /// * `min_age_ms` - 宽限期（毫秒），只清创建时间早于「现在 - 该值」的行
    /// * `batch` - 单轮最多删多少行
    /// * `db` - 数据库连接，如果未提供则使用全局数据库连接
    ///
    /// ## 返回值
    /// `Ro.extra` 是实际删掉的行数；正文字符串写清「删了几条、还剩没剩」
    #[db_unwrap]
    #[log_call]
    pub async fn cleanup_orphaned<C>(
        min_age_ms: i64,
        batch: u32,
        #[skip_log] db: Option<&C>,
    ) -> Result<Ro<U64>, SvcError>
    where
        C: ConnectionTrait,
    {
        // now_ms 返回 u64、库里 create_ms 是 i64：毫秒时间戳远小于 i64::MAX，转换不会溢出
        let create_ms_before = now_ms() as i64 - min_age_ms;
        let page = OssObjDao::find_orphaned_before(create_ms_before, batch as u64, db).await?;
        let taken = page.len();
        let mut deleted: u64 = 0;
        // 单条失败不终止整轮：一条记录的文件权限/路径异常不该让后面 499 条陪葬。
        // 失败的留在库里，下一轮还在候选集里，不会丢。
        for item in page {
            // 显式指定事务类型：`db` 传 None 时由 `transaction_required` 自己开事务，
            // 泛型 `C` 没有别的推断来源。
            match Self::del_with_file::<sea_orm::DatabaseTransaction>(item.id.into(), None).await {
                Ok(_) => deleted += 1,
                Err(error) => warn!("清理孤立对象 {} 失败，留待下一轮：{error}", item.id),
            }
        }

        let msg = if (taken as u64) < batch as u64 {
            format!("清理孤立对象 {deleted} 条（已清空）")
        } else {
            format!("清理孤立对象 {deleted} 条（达到单轮上限 {batch}，剩余留待下一轮）")
        };
        Ok(Ro::success(msg).extra(Some(U64::from(deleted))))
    }

    /// # 根据哈希值和大小获取记录信息
    ///
    /// 通过提供的哈希值和文件大小从数据库中查询相应的记录，如果找到则返回封装了Vo的Ro对象，否则返回对象的extra为None
    ///
    /// ## 参数
    /// * `hash` - 文件的哈希值
    /// * `size` - 文件的大小
    /// * `db` - 数据库连接，如果未提供则使用全局数据库连接
    ///
    /// ## 返回值
    /// * `Ok(Ro<Vo>)` - 查询成功，如果记录存在，返回封装了Vo的Ro对象，如果不存在则返回对象的extra为None
    /// * `Err(SvcError)` - 查询失败，可能是数据库错误
    #[db_unwrap]
    #[log_call]
    pub async fn get_by_hash_and_size<C>(
        hash: &str,
        size: &U64,
        #[skip_log] db: Option<&C>,
    ) -> Result<Ro<OssObjVo>, SvcError>
    where
        C: ConnectionTrait,
    {
        let query_dto = OssObjQueryDto::builder()
            .hash(Some(hash.to_string()))
            .size(Some(*size))
            .build();
        Self::get_by_query_dto(query_dto, Some(db)).await
    }
}
