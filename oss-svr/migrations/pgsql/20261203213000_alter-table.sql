-- ============================================================
-- 模型变更：oss_obj 增加 idx_oss_obj_create_ms（create_ms 普通索引）
--
-- 对应 model/oss-pgsql.pdm 里 oss_obj 的独立 Index 与
-- model/create-table-pgsql.sql 的 `create index idx_oss_obj_create_ms`。
--
-- 为什么需要：孤儿对象清理（jobx 计划任务，见 wkr/orphan_wkr.rs）每轮执行
--
--   select * from oss_obj
--    where id not in (select obj_id from oss_obj_ref)
--      and create_ms < $1
--    order by create_ms asc
--    limit $2
--
-- oss_obj 上原本只有 PK / ak_path / ak_size_and_hash 三个索引，create_ms 没有索引，
-- 因此这条查询只能整表扫 + 排序。稳态下孤儿是少数甚至为零，每轮却都要扫完整张表，
-- 成本与对象总数成正比、与「要清的条数」无关。有了 create_ms 索引后可以按序走索引、
-- 命中够 limit 就停，成本与「要清的条数」成正比。
--
-- 同理先例：syn 给同类「按时间窗口周期清理」的表也建了同款索引
-- （idx_syn_idem_create_ms、idx_syn_delivery_log_create_ms）。
--
-- 关于锁：sqlx 的迁移在事务里执行，**不能**用 CREATE INDEX CONCURRENTLY。
-- oss_obj 若已积了较多行，部署前请先手工并发建好同名索引：
--     create index concurrently if not exists idx_oss_obj_create_ms on oss_obj (create_ms);
-- 之后本迁移因 if not exists 直接跳过，启动时就不会再阻塞写入。
--
-- 幂等：已按新模型建过表的库跳过，可重复执行。
-- ============================================================

create index if not exists idx_oss_obj_create_ms on oss_obj (
create_ms
);
