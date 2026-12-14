import {
  useEffect,
  useRef,
  useState,
  type DragEvent,
} from "react";
import { useSearchParams } from "react-router-dom";
import {
  AlertTriangle,
  Download,
  Eye,
  FileUp,
  RefreshCw,
  Search,
  Trash2,
  UploadCloud,
  X,
} from "lucide-react";
import { buckets, files, uploadFile } from "@/lib/api";
import type { Bucket, FileRef, Page } from "@/lib/api";
import { fileKind, formatBytes, formatTime, shortId } from "@/lib/format";
import { useDebounce } from "@/hooks/use-debounce";
import { Badge, Button, EmptyState, Field, Hint, Input, Panel, Select } from "@/components/ui/primitives";
import { Modal, useToast } from "@/components/ui/overlay";
import { AuditPasswordField, verifyAuditPassword } from "@/components/ui/audit-password";
import { TableShell, Th } from "@/components/data-table";

/** 列设置条目：与表头一一对应（序号列固定保留） */
const COLUMNS = [
  { key: "name", label: "文件" },
  { key: "bucket", label: "存储桶" },
  { key: "size", label: "大小" },
  { key: "status", label: "状态" },
  { key: "create", label: "上传时间" },
  { key: "ops", label: "操作" },
];

export function FilesPage() {
  const toast = useToast();
  const [params, setParams] = useSearchParams();
  const selectedBucket = params.get("bucket") ?? "";
  const [bucketList, setBucketList] = useState<Bucket[]>([]);
  const [keyword, setKeyword] = useState("");
  const debouncedKeyword = useDebounce(keyword);
  const [page, setPage] = useState(1);
  /** 排序：默认上传时间倒序；三态循环按后端 `_orderBy` 下发 */
  const [sort, setSort] = useState<{ key: string; dir: "asc" | "desc" } | null>(null);
  const [data, setData] = useState<Page<FileRef> | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  const [selectedFile, setSelectedFile] = useState<File | null>(null);
  const [dragging, setDragging] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [progress, setProgress] = useState(0);
  const uploadController = useRef<AbortController | null>(null);
  const fileInput = useRef<HTMLInputElement | null>(null);

  const [previewTarget, setPreviewTarget] = useState<FileRef | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<FileRef | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [auditPassword, setAuditPassword] = useState("");
  const [auditError, setAuditError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    buckets
      .list()
      .then((list) => {
        if (alive) setBucketList(list);
      })
      .catch((error: unknown) => {
        if (alive) toast.error(error instanceof Error ? error.message : "加载存储桶失败");
      });
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reloadKey]);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    setLoadError(null);
    files
      .page({
        bucketId: selectedBucket || undefined,
        page,
        size: 20,
        keyword: debouncedKeyword,
        orderBy: sort ? `${sort.key}:${sort.dir}` : "create_ms:desc",
      })
      .then((result) => {
        if (alive) setData(result ?? null);
      })
      .catch((error: unknown) => {
        if (alive) {
          const message = error instanceof Error ? error.message : "加载文件列表失败";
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
  }, [selectedBucket, page, debouncedKeyword, reloadKey, sort]);

  /** 三态：未激活 → 升序 → 降序 → 未激活（回到默认上传时间倒序） */
  const handleSort = (key: string) => {
    setPage(1);
    setSort((current) => {
      if (current?.key !== key) return { key, dir: "asc" };
      return current.dir === "asc" ? { key, dir: "desc" } : null;
    });
  };

  const setBucket = (id: string) => {
    if (id) setParams({ bucket: id });
    else setParams({});
    setPage(1);
  };

  const onDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault();
    setDragging(false);
    const dropped = event.dataTransfer.files?.[0];
    if (dropped) setSelectedFile(dropped);
  };

  const startUpload = async () => {
    if (!selectedFile) {
      toast.error("请先选择要上传的文件");
      return;
    }
    if (!selectedBucket) {
      toast.error("请先选择上传到的存储桶");
      return;
    }
    const bucket = bucketList.find((item) => item.id === selectedBucket);
    if (!bucket) {
      toast.error("存储桶信息尚未加载完成");
      return;
    }

    const controller = new AbortController();
    uploadController.current = controller;
    setUploading(true);
    setProgress(0);
    try {
      const created = await uploadFile(bucket.name, selectedFile, {
        onProgress: setProgress,
        signal: controller.signal,
      });
      toast.success(`上传成功：${created.name || selectedFile.name}`);
      setSelectedFile(null);
      if (fileInput.current) fileInput.current.value = "";
      setReloadKey((key) => key + 1);
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") toast.info("已取消上传");
      else toast.error(error instanceof Error ? error.message : "上传失败");
    } finally {
      setUploading(false);
      uploadController.current = null;
    }
  };

  const remove = async () => {
    if (!deleteTarget) return;
    setDeleting(true);
    setAuditError(null);
    let verified = false;
    try {
      const result = await verifyAuditPassword(auditPassword);
      verified = true;
      if (result?.pswdKind === "login") toast.info("当前账号未设置审核口令，已按登录口令校验通过");
      await files.remove(deleteTarget.id);
      toast.success("文件引用已删除");
      setDeleteTarget(null);
      setAuditPassword("");
      setReloadKey((key) => key + 1);
    } catch (error) {
      const message = error instanceof Error ? error.message : "删除文件引用失败";
      if (!verified) setAuditError(message);
      else toast.error(message);
    } finally {
      setDeleting(false);
    }
  };

  const openDelete = (file: FileRef) => {
    setDeleteTarget(file);
    setAuditPassword("");
    setAuditError(null);
  };

  const closeDelete = () => {
    if (deleting) return;
    setDeleteTarget(null);
    setAuditPassword("");
    setAuditError(null);
  };

  const total = Number(data?.total ?? 0);
  const rows = data?.list ?? [];
  const selectedBucketName = bucketList.find((item) => item.id === selectedBucket)?.name;

  const previewBody = (ref: FileRef) => {
    const url = files.previewUrl(ref);
    if (!url) {
      return (
        <div className="py-10 text-center text-sm text-muted">
          该文件没有预览地址，请下载后查看。
        </div>
      );
    }
    const kind = fileKind(ref.name, ref.ext);
    if (kind === "image")
      return <img src={url} alt={ref.name} className="mx-auto max-h-[60vh] max-w-full object-contain" />;
    if (kind === "video")
      return <video src={url} controls className="max-h-[60vh] w-full rounded-lg bg-black" />;
    if (kind === "audio")
      return <audio src={url} controls className="w-full" />;
    if (kind === "pdf" || kind === "text")
      return (
        <iframe
          src={url}
          title={ref.name}
          className="h-[60vh] w-full rounded-lg border border-line bg-surface"
        />
      );
    return (
      <div className="py-10 text-center text-sm text-muted">
        该类型不支持在线预览。
        <a href={url} target="_blank" rel="noreferrer" className="ml-2 text-accent hover:underline">
          新窗口打开
        </a>
      </div>
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold tracking-tight text-ink">文件台</h2>
          <p className="mt-1 text-xs text-muted">上传、预览、下载与删除存储桶下的文件引用</p>
        </div>
        <Button size="sm" onClick={() => setReloadKey((key) => key + 1)} disabled={loading}>
          <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
          刷新列表
        </Button>
      </div>

      <Panel
        title="上传文件"
        description={
          selectedBucketName
            ? `目标桶：${selectedBucketName}。服务端按内容 SHA-256 去重，相同文件只落一份磁盘数据。`
            : "请先选择一个存储桶，再把文件拖进下面的区域。"
        }
      >
        <div className="grid gap-4 md:grid-cols-[minmax(0,1fr)_240px]">
          <div
            onDragOver={(event) => {
              event.preventDefault();
              setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={onDrop}
            className={`flex min-h-[132px] flex-col items-center justify-center rounded-xl border border-dashed px-4 py-5 text-center transition-colors ${
              dragging ? "oss-dropzone-active" : "border-line-strong bg-sunken"
            }`}
          >
            <UploadCloud className="h-7 w-7 text-accent" />
            <p className="mt-2 text-sm font-medium text-ink-soft">
              {selectedFile ? selectedFile.name : "把文件拖到这里，或点击选择"}
            </p>
            <p className="mt-1 text-[11px] text-muted">
              {selectedFile ? formatBytes(selectedFile.size) : "单文件大小上限由 oss-svr 配置决定（默认 100 MiB）"}
            </p>
            <div className="mt-3 flex items-center gap-2">
              <input
                ref={fileInput}
                type="file"
                className="hidden"
                onChange={(event) => setSelectedFile(event.target.files?.[0] ?? null)}
              />
              <Button size="sm" onClick={() => fileInput.current?.click()} disabled={uploading}>
                <FileUp className="h-3.5 w-3.5" />
                选择文件
              </Button>
              {selectedFile && (
                <Button size="sm" variant="ghost" onClick={() => setSelectedFile(null)} disabled={uploading}>
                  <X className="h-3.5 w-3.5" />
                  清除
                </Button>
              )}
              <Button
                size="sm"
                variant="primary"
                onClick={() => void startUpload()}
                disabled={uploading || !selectedFile || !selectedBucket}
              >
                {uploading ? `上传中 ${Math.round(progress * 100)}%` : "开始上传"}
              </Button>
              {uploading && (
                <Button size="sm" variant="ghost" onClick={() => uploadController.current?.abort()}>
                  取消
                </Button>
              )}
            </div>
            {uploading && (
              <div className="mt-3 h-1.5 w-full max-w-sm overflow-hidden rounded-full bg-line">
                <div
                  className="h-full rounded-full bg-accent transition-[width]"
                  style={{ width: `${Math.round(progress * 100)}%` }}
                />
              </div>
            )}
          </div>

          <div className="space-y-4">
            <Field label="目标存储桶">
              <Select
                value={selectedBucket}
                onChange={(event) => setBucket(event.target.value)}
              >
                <option value="">全部桶（仅浏览）</option>
                {bucketList.map((bucket) => (
                  <option key={bucket.id} value={bucket.id} disabled={!bucket.enabled}>
                    {bucket.name}
                    {bucket.enabled ? "" : "（已禁用）"}
                  </option>
                ))}
              </Select>
            </Field>
            <div className="rounded-lg border border-line bg-sunken p-3 text-[11px] leading-relaxed text-muted">
              上传接口要求 multipart 的 <code className="font-mono">file</code> 字段排在最后；
              前端不预先计算 hash，服务端按实际收到的字节计算并校验。
            </div>
          </div>
        </div>
      </Panel>

      <Panel
        className="min-h-0 flex-1"
        bodyClassName="flex min-h-0 flex-1 flex-col p-5"
        title="文件引用"
        description={`共 ${total} 条引用${selectedBucketName ? ` · 桶 ${selectedBucketName}` : ""}`}
        actions={
          <div className="relative">
            <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-muted" />
            <Input
              className="h-8 w-52 pl-8 text-xs"
              placeholder="搜索文件名 / URL"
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
                <span>文件列表加载失败：{loadError}</span>
                <Button size="xs" onClick={() => setReloadKey((key) => key + 1)} disabled={loading}>
                  重试
                </Button>
              </div>
            </Hint>
          </div>
        )}
        <TableShell
              pageKey="files"
              minWidth={900}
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
                    <Th sortKey="name" sort={sort} onSort={handleSort}>文件</Th>
                    <Th>存储桶</Th>
                    <Th align="right">大小</Th>
                    <Th sortKey="enabled" sort={sort} onSort={handleSort}>状态</Th>
                    <Th sortKey="create_ms" sort={sort} onSort={handleSort}>上传时间</Th>
                    <Th align="right">操作</Th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-line">
                  {loading && (
                    <tr>
                      <td colSpan={7} className="py-12 text-center text-xs text-muted">正在加载…</td>
                    </tr>
                  )}
                  {!loading && !loadError && !rows.length && (
                    <tr>
                      <td colSpan={7}>
                        <EmptyState title="没有文件引用" description="选一个桶并上传文件，或换个搜索关键字。" />
                      </td>
                    </tr>
                  )}
                  {rows.map((ref) => (
                    <tr key={ref.id} className="hover:bg-sunken/60">
                      <td className="py-3 pr-3">
                        <div className="max-w-[240px] truncate font-medium text-ink" title={ref.name}>
                          {ref.name}
                        </div>
                        <div className="font-mono text-[10px] text-muted">
                          obj #{shortId(ref.objId)} · ref #{shortId(ref.id)}
                        </div>
                      </td>
                      <td className="py-3 pr-3 text-xs text-ink-soft">{ref.ossBucket?.name ?? "—"}</td>
                      <td className="tnum py-3 pr-3 text-right text-xs text-ink-soft">
                        {formatBytes(ref.ossObj?.size)}
                      </td>
                      <td className="py-3 pr-3">
                        <div className="flex flex-wrap gap-1">
                          <Badge tone={ref.enabled ? "success" : "neutral"}>
                            {ref.enabled ? "启用" : "禁用"}
                          </Badge>
                          {!ref.ossObj?.completed && <Badge tone="warn">未完成</Badge>}
                        </div>
                      </td>
                      <td className="py-3 pr-3 text-xs text-muted">{formatTime(ref.createMs)}</td>
                      <td className="py-3 text-right">
                        <div className="flex justify-end gap-1">
                          <Button
                            size="sm"
                            variant="ghost"
                            onClick={() => setPreviewTarget(ref)}
                            disabled={!files.previewUrl(ref)}
                            title="预览"
                          >
                            <Eye className="h-3.5 w-3.5" />
                          </Button>
                          <a
                            href={files.downloadUrl(ref)}
                            title="下载"
                            className="inline-flex h-8 items-center gap-1.5 rounded-lg px-3 text-xs text-ink-soft hover:bg-sunken"
                          >
                            <Download className="h-3.5 w-3.5" />
                            下载
                          </a>
                          <Button size="sm" variant="ghost" onClick={() => openDelete(ref)} title="删除引用">
                            <Trash2 className="h-3.5 w-3.5 text-danger" />
                          </Button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
        </TableShell>
      </Panel>

      <Modal
        open={!!previewTarget}
        title={previewTarget ? `预览 · ${previewTarget.name}` : "预览"}
        onClose={() => setPreviewTarget(null)}
        dismissable
        width="max-w-5xl"
      >
        {previewTarget && previewBody(previewTarget)}
      </Modal>

      <Modal
        open={!!deleteTarget}
        title="删除文件引用"
        onClose={closeDelete}
        dismissable={!deleting}
        footer={
          <>
            <Button size="sm" onClick={closeDelete} disabled={deleting}>取消</Button>
            <Button
              size="sm"
              variant="danger"
              loading={deleting}
              onClick={() => void remove()}
              disabled={!auditPassword.trim()}
            >
              确认删除
            </Button>
          </>
        }
      >
        <div className="space-y-4">
          <div className="flex gap-3 rounded-lg border border-danger/20 bg-danger-soft p-3 text-xs leading-relaxed text-danger">
            <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
            <span>
              将删除引用 <strong className="font-mono">{deleteTarget?.name}</strong>。
              物理对象只有在没有任何引用指向它时，才会被服务端孤儿清理任务回收；本次操作不可恢复。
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
