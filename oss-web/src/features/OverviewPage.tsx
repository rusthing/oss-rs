import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import {
  ArrowUpRight,
  Database,
  Download,
  Eye,
  Files,
  HardDrive,
  RefreshCw,
  ShieldCheck,
} from "lucide-react";
import { buckets, files } from "@/lib/api";
import type { Bucket, FileRef } from "@/lib/api";
import { formatBytes, formatTime, shortId } from "@/lib/format";
import { Badge, Button, EmptyState, Hint, Panel } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";
import { TableShell, Th } from "@/components/data-table";

interface OverviewData {
  bucketList: Bucket[];
  fileCount: number;
  recent: FileRef[];
}

export function OverviewPage() {
  const toast = useToast();
  const [data, setData] = useState<OverviewData | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadKey, setReloadKey] = useState(0);

  useEffect(() => {
    let alive = true;
    setLoading(true);
    setLoadError(null);
    Promise.all([
      buckets.list(),
      files.page({ size: 6, orderBy: "create_ms:desc" }),
    ])
      .then(([bucketList, page]) => {
        if (!alive) return;
        setData({
          bucketList,
          fileCount: Number(page?.total ?? 0),
          recent: page?.list ?? [],
        });
      })
      .catch((error: unknown) => {
        if (alive) {
          const message = error instanceof Error ? error.message : "加载总览失败";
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
    // toast.error 每次渲染都是新函数，不进依赖，避免重复拉取。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reloadKey]);

  const enabledCount = data?.bucketList.filter((bucket) => bucket.enabled).length ?? 0;
  const unavailable = !data && Boolean(loadError);
  const stats = [
    { label: "存储桶", value: data ? String(data.bucketList.length) : unavailable ? "—" : "0", hint: `其中 ${enabledCount} 个已启用`, icon: Database, tone: "text-accent" },
    { label: "已启用桶", value: data ? String(enabledCount) : unavailable ? "—" : "0", hint: "禁用桶不可上传", icon: ShieldCheck, tone: "text-success" },
    { label: "文件引用", value: data ? String(data.fileCount) : unavailable ? "—" : "0", hint: "全库引用条数", icon: Files, tone: "text-violet" },
    { label: "最近上传", value: data ? String(data.recent.length) : unavailable ? "—" : "0", hint: "最新 6 条记录", icon: HardDrive, tone: "text-info" },
  ];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-lg font-semibold tracking-tight text-ink">对象存储总览</h2>
          <p className="mt-1 text-xs text-muted">桶、文件引用与最近上传的实时快照</p>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" onClick={() => setReloadKey((key) => key + 1)} disabled={loading}>
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
            刷新
          </Button>
          <Link
            to="/files"
            className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-accent px-3 text-xs font-medium text-on-accent hover:bg-accent-strong"
          >
            上传文件
            <ArrowUpRight className="h-3.5 w-3.5" />
          </Link>
        </div>
      </div>

      {loadError && (
        <div role="alert">
          <Hint tone="danger">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>对象存储总览加载失败：{loadError}</span>
              <Button size="xs" onClick={() => setReloadKey((key) => key + 1)} disabled={loading}>重试</Button>
            </div>
          </Hint>
        </div>
      )}

      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-4">
        {stats.map(({ label, value, hint, icon: Icon, tone }) => (
          <div key={label} className="rounded-panel border border-line bg-surface p-4 shadow-panel">
            <div className="flex items-start justify-between">
              <span className="text-xs font-medium text-muted">{label}</span>
              <Icon className={`h-4 w-4 ${tone}`} />
            </div>
            <div className="tnum mt-2 text-2xl font-semibold text-ink">{value}</div>
            <div className="mt-1 text-[11px] text-muted">{hint}</div>
          </div>
        ))}
      </div>

      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_260px]">
        <Panel
          title="最近上传"
          description="按创建时间倒序展示最新的文件引用"
          actions={
            <Link to="/files" className="text-xs font-medium text-accent hover:underline">
              查看全部
            </Link>
          }
        >
          <TableShell minWidth={620} fill={false} seq={false} fixedColumns={false}>
                <thead>
                  <tr className="border-b border-line text-[11px] uppercase tracking-wide text-muted">
                    <Th>文件</Th>
                    <Th>存储桶</Th>
                    <Th align="right">大小</Th>
                    <Th>上传时间</Th>
                    <Th align="right">操作</Th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-line">
                  {loading && (
                    <tr>
                      <td colSpan={5} className="py-10 text-center text-xs text-muted">正在加载…</td>
                    </tr>
                  )}
                  {!loading && !loadError && !data?.recent.length && (
                    <tr>
                      <td colSpan={5}>
                        <EmptyState title="还没有文件引用" description="到文件台上传第一个文件吧。" />
                      </td>
                    </tr>
                  )}
                  {data?.recent.map((ref) => (
                    <tr key={ref.id} className="hover:bg-sunken/60">
                      <td className="py-2.5 pr-3">
                        <div className="max-w-[220px] truncate font-medium text-ink" title={ref.name}>
                          {ref.name}
                        </div>
                        <div className="font-mono text-[10px] text-muted">#{shortId(ref.id)}</div>
                      </td>
                      <td className="py-2.5 pr-3 text-xs text-ink-soft">{ref.ossBucket?.name ?? "—"}</td>
                      <td className="tnum py-2.5 pr-3 text-right text-xs text-ink-soft">
                        {formatBytes(ref.ossObj?.size)}
                      </td>
                      <td className="py-2.5 pr-3 text-xs text-muted">{formatTime(ref.createMs)}</td>
                      <td className="py-2.5 text-right">
                        <div className="flex justify-end gap-1">
                          {ref.previewUrl && (
                            <a
                              href={files.previewUrl(ref) ?? undefined}
                              target="_blank"
                              rel="noreferrer"
                              title="预览"
                              className="rounded-md p-1.5 text-muted hover:bg-accent-soft hover:text-accent"
                            >
                              <Eye className="h-3.5 w-3.5" />
                            </a>
                          )}
                          <a
                            href={files.downloadUrl(ref)}
                            title="下载"
                            className="rounded-md p-1.5 text-muted hover:bg-accent-soft hover:text-accent"
                          >
                            <Download className="h-3.5 w-3.5" />
                          </a>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
          </TableShell>
        </Panel>

        <div className="space-y-4">
          <Panel title="快速开始">
            <div className="space-y-3 text-xs leading-relaxed text-ink-soft">
              <p>1. 先在「存储桶」创建并启用一个桶。</p>
              <p>2. 在「文件台」选择桶并上传文件。</p>
              <p>3. 用返回的引用地址下载或在线预览。</p>
              <div className="pt-1">
                <Badge tone="info">服务端按 SHA-256 去重</Badge>
              </div>
            </div>
          </Panel>
          <Panel title="存储桶状态">
            <div className="space-y-2">
              {(data?.bucketList ?? []).slice(0, 6).map((bucket) => (
                <div key={bucket.id} className="flex items-center justify-between gap-2 text-xs">
                  <span className="min-w-0 truncate text-ink-soft" title={bucket.name}>
                    {bucket.name}
                  </span>
                  <Badge tone={bucket.enabled ? "success" : "neutral"}>
                    {bucket.enabled ? "启用" : "禁用"}
                  </Badge>
                </div>
              ))}
              {!loadError && !data?.bucketList.length && <p className="text-xs text-muted">暂无存储桶</p>}
              {loadError && !data && <p className="text-xs text-muted">存储桶状态暂不可用</p>}
            </div>
          </Panel>
        </div>
      </div>
    </div>
  );
}
