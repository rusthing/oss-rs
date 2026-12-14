import { useEffect, useState, type FormEvent } from "react";
import {
  AlertTriangle,
  Database,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Trash2,
} from "lucide-react";
import { buckets } from "@/lib/api";
import type { Bucket, BucketInput, Page } from "@/lib/api";
import { formatTime, shortId } from "@/lib/format";
import { useDebounce } from "@/hooks/use-debounce";
import { Badge, Button, EmptyState, Field, Hint, Input, Panel } from "@/components/ui/primitives";
import { Modal, useToast } from "@/components/ui/overlay";
import { AuditPasswordField, verifyAuditPassword } from "@/components/ui/audit-password";
import { TableShell, Th } from "@/components/data-table";

const EMPTY_FORM: BucketInput = { name: "", remark: null, enabled: true };

/** 列设置条目：与表头一一对应（序号列固定保留） */
const COLUMNS = [
  { key: "name", label: "名称" },
  { key: "remark", label: "备注" },
  { key: "enabled", label: "状态" },
  { key: "create", label: "创建时间" },
  { key: "ops", label: "操作" },
];

export function BucketsPage() {
  const toast = useToast();
  const [keyword, setKeyword] = useState("");
  const debouncedKeyword = useDebounce(keyword);
  const [page, setPage] = useState(1);
  const [sort, setSort] = useState<{ key: string; dir: "asc" | "desc" } | null>({ key: "name", dir: "asc" });
  const [data, setData] = useState<Page<Bucket> | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  const [editorOpen, setEditorOpen] = useState(false);
  const [editing, setEditing] = useState<Bucket | null>(null);
  const [form, setForm] = useState<BucketInput>(EMPTY_FORM);
  const [saving, setSaving] = useState(false);

  const [deleteTarget, setDeleteTarget] = useState<Bucket | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [auditPassword, setAuditPassword] = useState("");
  const [auditError, setAuditError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    setLoadError(null);
    buckets
      .page({ page, size: 20, keyword: debouncedKeyword, orderBy: sort ? `${sort.key}:${sort.dir}` : "name:asc" })
      .then((result) => {
        if (alive) setData(result ?? null);
      })
      .catch((error: unknown) => {
        if (alive) {
          const message = error instanceof Error ? error.message : "加载存储桶失败";
          setLoadError(message);
          toast.error(message);
        }
      })
      .finally(() => {
        if (alive) setLoading(false);
      });
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [page, debouncedKeyword, reloadKey, sort]);

  const openCreate = () => {
    setEditing(null);
    setForm(EMPTY_FORM);
    setEditorOpen(true);
  };

  const openEdit = (bucket: Bucket) => {
    setEditing(bucket);
    setForm({ name: bucket.name, remark: bucket.remark, enabled: bucket.enabled });
    setEditorOpen(true);
  };

  const submit = async (event?: FormEvent) => {
    event?.preventDefault();
    const name = form.name.trim();
    if (!name || name.length > 50) {
      toast.error("桶名称长度需在 1~50 个字符之间");
      return;
    }
    if ((form.remark ?? "").length > 50) {
      toast.error("备注最多 50 个字符");
      return;
    }
    setSaving(true);
    try {
      const input: BucketInput = { name, remark: form.remark?.trim() || null, enabled: form.enabled };
      if (editing) await buckets.update(editing.id, input);
      else await buckets.create(input);
      toast.success(editing ? "存储桶已更新" : "存储桶已创建");
      setEditorOpen(false);
      setReloadKey((key) => key + 1);
    } catch (error) {
      toast.error(error instanceof Error ? error.message : "保存存储桶失败");
    } finally {
      setSaving(false);
    }
  };

  const remove = async (cascade: boolean) => {
    if (!deleteTarget) return;
    setDeleting(true);
    setAuditError(null);
    let verified = false;
    try {
      const result = await verifyAuditPassword(auditPassword);
      verified = true;
      if (result?.pswdKind === "login") toast.info("当前账号未设置审核口令，已按登录口令校验通过");
      if (cascade) await buckets.removeCascade(deleteTarget.id);
      else await buckets.remove(deleteTarget.id);
      toast.success(cascade ? "存储桶及其引用已删除" : "存储桶已删除");
      setDeleteTarget(null);
      setAuditPassword("");
      setReloadKey((key) => key + 1);
    } catch (error) {
      const message = error instanceof Error ? error.message : "删除存储桶失败";
      if (!verified) setAuditError(message);
      else toast.error(message);
    } finally {
      setDeleting(false);
    }
  };

  const openDelete = (bucket: Bucket) => {
    setDeleteTarget(bucket);
    setAuditPassword("");
    setAuditError(null);
  };

  const closeDelete = () => {
    if (deleting) return;
    setDeleteTarget(null);
    setAuditPassword("");
    setAuditError(null);
  };

  /** 三态：未激活 → 升序 → 降序 → 未激活（回到默认 name 升序） */
  const handleSort = (key: string) => {
    setPage(1);
    setSort((current) => {
      if (current?.key !== key) return { key, dir: "asc" };
      return current.dir === "asc" ? { key, dir: "desc" } : null;
    });
  };

  const total = Number(data?.total ?? 0);
  const rows = data?.list ?? [];

  return (
    <div className="flex h-full min-h-0 flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold tracking-tight text-ink">存储桶</h2>
          <p className="mt-1 text-xs text-muted">桶是文件的逻辑分组，名称会参与服务端磁盘路径</p>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" onClick={() => setReloadKey((key) => key + 1)} disabled={loading}>
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新
          </Button>
          <Button size="sm" variant="primary" onClick={openCreate}>
            <Plus className="h-3.5 w-3.5" />
            新建存储桶
          </Button>
        </div>
      </div>

      <Panel
        className="min-h-0 flex-1"
        bodyClassName="flex min-h-0 flex-1 flex-col p-5"
        title="桶列表"
        description={`共 ${total} 个存储桶`}
        actions={
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-muted" />
            <Input
              className="h-8 w-52 pl-8 text-xs"
              placeholder="搜索桶名 / 备注"
              value={keyword}
              onChange={(event) => {
                setKeyword(event.target.value);
                setPage(1);
              }}
            />
          </div>
        }
      >
        {loadError && (
          <div role="alert" className="mb-3">
            <Hint tone="danger">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <span>存储桶列表加载失败：{loadError}</span>
                <Button size="xs" onClick={() => setReloadKey((key) => key + 1)} disabled={loading}>
                  重试
                </Button>
              </div>
            </Hint>
          </div>
        )}
        <TableShell
              pageKey="buckets"
              minWidth={760}
              total={total}
              onRefresh={() => setReloadKey((key) => key + 1)}
              refreshing={loading}
              columns={COLUMNS}
              footer={
                <div className="flex items-center justify-between text-xs text-muted">
                  <span>
                    第 {page} / {Math.max(1, Math.ceil(total / 20))} 页
                  </span>
                  <div className="flex gap-2">
                    <Button size="sm" disabled={page <= 1} onClick={() => setPage((value) => value - 1)}>
                      上一页
                    </Button>
                    <Button size="sm" disabled={page * 20 >= total} onClick={() => setPage((value) => value + 1)}>
                      下一页
                    </Button>
                  </div>
                </div>
              }
            >
                <thead>
                  <tr className="border-b border-line text-[11px] uppercase tracking-wide text-muted">
                    <Th sortKey="name" sort={sort} onSort={handleSort}>名称</Th>
                    <Th sortKey="remark" sort={sort} onSort={handleSort}>备注</Th>
                    <Th sortKey="enabled" sort={sort} onSort={handleSort}>状态</Th>
                    <Th sortKey="create_ms" sort={sort} onSort={handleSort}>创建时间</Th>
                    <Th align="right">操作</Th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-line">
                  {loading && (
                    <tr>
                      <td colSpan={5} className="py-12 text-center text-xs text-muted">正在加载…</td>
                    </tr>
                  )}
                  {!loading && !loadError && !rows.length && (
                    <tr>
                      <td colSpan={5}>
                        <EmptyState title="没有匹配的存储桶" description="换个关键字，或新建一个桶开始使用。" />
                      </td>
                    </tr>
                  )}
                  {rows.map((bucket) => (
                    <tr key={bucket.id} className="hover:bg-sunken/60">
                      <td className="py-3 pr-3">
                        <div className="flex items-center gap-2">
                          <div className="flex h-7 w-7 items-center justify-center rounded-md bg-accent-soft text-accent">
                            <Database className="h-3.5 w-3.5" />
                          </div>
                          <div>
                            <div className="font-medium text-ink">{bucket.name}</div>
                            <div className="font-mono text-[10px] text-muted">#{shortId(bucket.id)}</div>
                          </div>
                        </div>
                      </td>
                      <td className="py-3 pr-3 text-xs text-ink-soft">
                        {bucket.remark || <span className="text-muted">—</span>}
                      </td>
                      <td className="py-3 pr-3">
                        <Badge tone={bucket.enabled ? "success" : "neutral"}>
                          {bucket.enabled ? "启用" : "禁用"}
                        </Badge>
                      </td>
                      <td className="py-3 pr-3 text-xs text-muted">{formatTime(bucket.createMs)}</td>
                      <td className="py-3 text-right">
                        <div className="flex justify-end gap-1">
                          <Button size="sm" variant="ghost" onClick={() => openEdit(bucket)}>
                            <Pencil className="h-3.5 w-3.5" />
                            编辑
                          </Button>
                          <Button size="sm" variant="ghost" onClick={() => openDelete(bucket)}>
                            <Trash2 className="h-3.5 w-3.5 text-danger" />
                            删除
                          </Button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
        </TableShell>
      </Panel>

      <Modal
        open={editorOpen}
        title={editing ? `编辑存储桶 · ${editing.name}` : "新建存储桶"}
        onClose={() => setEditorOpen(false)}
        dismissable={!saving}
        footer={
          <>
            <Button size="sm" onClick={() => setEditorOpen(false)}>取消</Button>
            <Button size="sm" variant="primary" onClick={() => void submit()} disabled={saving}>
              {saving ? "保存中…" : "保存"}
            </Button>
          </>
        }
      >
        <form onSubmit={submit} className="space-y-4">
          <Field label="桶名称" hint="1~50 个字符；创建后不建议修改，磁盘路径按桶名生成">
            <Input
              value={form.name}
              onChange={(event) => setForm((current) => ({ ...current, name: event.target.value }))}
              placeholder="例如 assets"
              maxLength={50}
              autoFocus
            />
          </Field>
          <Field label="备注">
            <Input
              value={form.remark ?? ""}
              onChange={(event) =>
                setForm((current) => ({ ...current, remark: event.target.value || null }))
              }
              placeholder="用途说明（最多 50 字）"
              maxLength={50}
            />
          </Field>
          <label className="flex items-center gap-2 text-sm text-ink-soft">
            <input
              type="checkbox"
              className="h-4 w-4 accent-accent"
              checked={form.enabled}
              onChange={(event) => setForm((current) => ({ ...current, enabled: event.target.checked }))}
            />
            启用该存储桶（禁用后无法上传）
          </label>
        </form>
      </Modal>

      <Modal
        open={!!deleteTarget}
        title={`删除存储桶 · ${deleteTarget?.name ?? ""}`}
        onClose={closeDelete}
        dismissable={!deleting}
        footer={
          <>
            <Button size="sm" onClick={closeDelete} disabled={deleting}>取消</Button>
            <Button
              size="sm"
              variant="danger"
              loading={deleting}
              onClick={() => void remove(false)}
              disabled={!auditPassword.trim()}
            >
              仅删除桶记录
            </Button>
            <Button
              size="sm"
              variant="danger"
              loading={deleting}
              onClick={() => void remove(true)}
              disabled={!auditPassword.trim()}
            >
              级联删除
            </Button>
          </>
        }
      >
        <div className="space-y-4">
          <div className="flex gap-3 rounded-lg border border-danger/20 bg-danger-soft p-3 text-xs leading-relaxed text-danger">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>
              删除不可恢复。若桶下还有文件引用，普通删除会被外键约束拒绝；
              「级联删除」会先删除该桶下的全部引用，失去引用的物理对象由服务端孤儿任务回收。
            </span>
          </div>
          <AuditPasswordField
            value={auditPassword}
            onChange={setAuditPassword}
            error={auditError ?? undefined}
            disabled={deleting}
            autoFocus
          />
        </div>
      </Modal>
    </div>
  );
}
