import {
  Children,
  cloneElement,
  isValidElement,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
} from "react";
import { ChevronDown, ChevronUp, Columns3, Maximize2, Minimize2, RotateCcw, Rows3, X } from "lucide-react";

/**
 * 表格规范件（对应 `adm-rs/doc/前端表格统一规范.md`）。
 *
 * oss 的表格是手写 `<table>`，所以这里用 cloneElement 往页面已有的
 * `thead > tr > th` / `tbody > tr > td` 上补序号列与列宽手柄，不动页面写法。
 *
 * 能力：序号列、表头吸顶（CSS）、列宽拖拽（双击复位）、列设置、密度、全屏、满高。
 */

const WIDTH_MIN = 72;
const WIDTH_MAX = 720;

function readJson<T>(key: string, fallback: T): T {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

function writeJson(key: string, value: unknown) {
  try {
    window.localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // 隐私模式下不可写：只在本会话生效
  }
}

type Density = "default" | "middle" | "compact";
const DENSITY_CYCLE: Density[] = ["default", "middle", "compact"];

export interface TableColumn {
  key: string;
  label: string;
}

function ToolButton({
  label,
  icon,
  onClick,
  active = false,
}: {
  label: string;
  icon: ReactNode;
  onClick: () => void;
  active?: boolean;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={active || undefined}
      onClick={onClick}
      className={`inline-flex h-7 w-7 items-center justify-center rounded-md border border-transparent text-muted transition-colors hover:bg-sunken hover:text-ink ${
        active ? "bg-sunken text-ink" : ""
      }`}
    >
      {icon}
    </button>
  );
}

function ColumnPanel({
  columns,
  hidden,
  onToggle,
  onReset,
  onClose,
}: {
  columns: TableColumn[];
  hidden: string[];
  onToggle: (key: string) => void;
  onReset: () => void;
  onClose: () => void;
}) {
  return (
    <div className="absolute right-0 top-9 z-50 w-[220px] rounded-lg border border-line bg-surface p-2 shadow-panel">
      <div className="flex items-center justify-between px-1 pb-1.5">
        <span className="text-[11px] font-medium text-ink">列设置</span>
        <div className="flex items-center gap-2">
          <button type="button" className="text-[11px] text-muted hover:text-ink" onClick={onReset}>
            重置
          </button>
          <button type="button" aria-label="关闭" className="text-muted hover:text-ink" onClick={onClose}>
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
      <ul className="max-h-[260px] overflow-y-auto">
        {columns.map((column, index) => (
          <li key={column.key}>
            <label
              className={`flex items-center gap-2 rounded px-1.5 py-1 text-xs ${
                index === 0 ? "cursor-not-allowed text-muted" : "cursor-pointer text-ink-soft hover:bg-sunken"
              }`}
            >
              <input
                type="checkbox"
                className="h-3.5 w-3.5 accent-accent"
                checked={!hidden.includes(column.key)}
                disabled={index === 0}
                onChange={() => onToggle(column.key)}
              />
              <span className="truncate">{column.label}</span>
            </label>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function TableShell({
  children,
  minWidth = 760,
  pageKey,
  fill = true,
  seq = true,
  total,
  onRefresh,
  refreshing = false,
  columns,
  headLeft,
  footer,
  fixedColumns = true,
}: {
  children: ReactNode;
  minWidth?: number;
  pageKey?: string;
  fill?: boolean;
  seq?: boolean;
  /** 主列表固定序号、首业务列与末列操作；摘要/弹窗小表可关闭。 */
  fixedColumns?: boolean;
  total?: number;
  onRefresh?: () => void;
  refreshing?: boolean;
  columns?: TableColumn[];
  headLeft?: ReactNode;
  /** 分页条：跟在表格下方、贴着底部，不参与滚动 */
  footer?: ReactNode;
}) {
  const [widths, setWidths] = useState<Record<number, number>>(() =>
    pageKey ? readJson<Record<number, number>>(`oss.table.widths.${pageKey}`, {}) : {},
  );
  const [hidden, setHidden] = useState<string[]>(() =>
    pageKey ? readJson<string[]>(`oss.table.hidden.${pageKey}`, []) : [],
  );
  const [density, setDensity] = useState<Density>(() => readJson<Density>("oss.table.density", "default"));
  const [panel, setPanel] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const dragRef = useRef<{ index: number; startX: number; startWidth: number } | null>(null);

  const hiddenIndex = useMemo(() => {
    const set = new Set<number>();
    if (!columns) return set;
    columns.forEach((column, index) => {
      if (hidden.includes(column.key)) set.add(index);
    });
    return set;
  }, [columns, hidden]);

  const onPointerMove = useCallback((event: PointerEvent) => {
    const drag = dragRef.current;
    if (!drag) return;
    const next = Math.round(Math.min(WIDTH_MAX, Math.max(WIDTH_MIN, drag.startWidth + event.clientX - drag.startX)));
    setWidths((current) => (current[drag.index] === next ? current : { ...current, [drag.index]: next }));
  }, []);

  const stopDrag = useCallback(() => {
    dragRef.current = null;
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", stopDrag);
    window.removeEventListener("pointercancel", stopDrag);
  }, [onPointerMove]);

  useEffect(() => stopDrag, [stopDrag]);

  useEffect(() => {
    if (pageKey) writeJson(`oss.table.widths.${pageKey}`, widths);
  }, [pageKey, widths]);

  useEffect(() => {
    if (pageKey) writeJson(`oss.table.hidden.${pageKey}`, hidden);
  }, [pageKey, hidden]);

  useEffect(() => {
    writeJson("oss.table.density", density);
  }, [density]);

  const beginDrag = (index: number, event: React.PointerEvent<HTMLSpanElement>) => {
    if (!pageKey) return;
    event.preventDefault();
    event.stopPropagation();
    const cell = event.currentTarget.closest("th");
    dragRef.current = { index, startX: event.clientX, startWidth: cell?.getBoundingClientRect().width ?? 160 };
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", stopDrag);
    window.addEventListener("pointercancel", stopDrag);
  };

  const decorateHead = (cell: ReactNode, index: number): ReactNode => {
    if (!isValidElement(cell) || !pageKey) return cell;
    const element = cell as ReactElement<{ children?: ReactNode }>;
    return cloneElement(element, {
      children: (
        <>
          {element.props.children}
          <span
            role="separator"
            aria-orientation="vertical"
            aria-label={`调整第 ${index + 1} 列宽度`}
            className="oss-col-resizer"
            onPointerDown={(event) => beginDrag(index, event)}
            onDoubleClick={(event) => {
              event.stopPropagation();
              setWidths((current) => {
                const next = { ...current };
                delete next[index];
                return next;
              });
            }}
          />
        </>
      ),
    });
  };

  const wrapCells = (cells: ReactNode, header: boolean): ReactNode => {
    const visibleIndexes = Children.toArray(cells)
      .map((_, index) => index)
      .filter((index) => !hiddenIndex.has(index));
    const firstVisible = visibleIndexes[0];
    const lastVisible = visibleIndexes.at(-1);
    return Children.map(cells, (cell, index) => {
      const decorated = header ? decorateHead(cell, index) : cell;
      if (!isValidElement(decorated)) return decorated;
      const element = decorated as ReactElement<{ className?: string }>;
      const stickyClass = fixedColumns && index === firstVisible
        ? "oss-col-first"
        : fixedColumns && index === lastVisible
          ? "oss-col-actions"
          : "";
      const hiddenClass = hiddenIndex.has(index) ? "hidden" : "";
      const className = [element.props.className ?? "", stickyClass, hiddenClass].filter(Boolean).join(" ");
      return className === element.props.className ? decorated : cloneElement(element, { className });
    });
  };

  let rowNo = 0;
  let colCount = 0;

  const body = Children.map(children, (section) => {
    if (!isValidElement(section)) return section;
    const element = section as ReactElement<{ children?: ReactNode }>;

    if (section.type === "thead") {
      return cloneElement(element, {
        children: Children.map(element.props.children, (row) => {
          if (!isValidElement(row) || row.type !== "tr") return row;
          const tr = row as ReactElement<{ children?: ReactNode }>;
          colCount = Math.max(colCount, Children.count(tr.props.children));
          const cells = wrapCells(tr.props.children, true);
          return cloneElement(tr, {
            children: seq
              ? [
                  <th key="__seq" scope="col" className="oss-col-seq text-right">
                    序号
                  </th>,
                  cells,
                ]
              : cells,
          });
        }),
      });
    }

    if (section.type === "tbody") {
      return cloneElement(element, {
        children: Children.map(element.props.children, (row) => {
          if (!isValidElement(row) || row.type !== "tr") return row;
          const tr = row as ReactElement<{ children?: ReactNode }>;
          const isPlaceholder = Children.toArray(tr.props.children).some(
            (cell) => isValidElement(cell) && (cell.props as { colSpan?: number }).colSpan !== undefined,
          );
          if (isPlaceholder) return row;
          rowNo += 1;
          const cells = wrapCells(tr.props.children, false);
          return cloneElement(tr, {
            children: seq
              ? [<td key="__seq" className="oss-col-seq text-right font-mono text-[11px] text-muted">{rowNo}</td>, cells]
              : cells,
          });
        }),
      });
    }

    return section;
  });

  const colWidths = Array.from({ length: Math.max(colCount, 1) });

  return (
    <div
      className={`relative flex min-w-0 flex-col ${fill ? "min-h-0 flex-1" : ""} ${
        fullscreen ? "fixed inset-0 z-[70] bg-surface p-4" : ""
      }`}
      data-spec-table="true"
    >
      {(columns || total !== undefined || onRefresh) && (
        <div className="flex shrink-0 items-center gap-2 pb-2">
          {headLeft}
          <div className="relative ml-auto flex items-center gap-1">
            {total !== undefined && <span className="tnum mr-1 text-[11.5px] text-muted">共 {total} 条</span>}
            {onRefresh && (
              <ToolButton
                label="刷新"
                icon={<RotateCcw className={`h-3.5 w-3.5 ${refreshing ? "animate-spin" : ""}`} />}
                onClick={onRefresh}
              />
            )}
            <ToolButton
              label="密度"
              active={density !== "default"}
              icon={<Rows3 className="h-3.5 w-3.5" />}
              onClick={() =>
                setDensity(DENSITY_CYCLE[(DENSITY_CYCLE.indexOf(density) + 1) % DENSITY_CYCLE.length] ?? "default")
              }
            />
            {columns && (
              <>
                <ToolButton
                  label="列设置"
                  active={hidden.length > 0}
                  icon={<Columns3 className="h-3.5 w-3.5" />}
                  onClick={() => setPanel((current) => !current)}
                />
                {panel && (
                  <ColumnPanel
                    columns={columns}
                    hidden={hidden}
                    onToggle={(key) =>
                      setHidden((current) =>
                        current.includes(key) ? current.filter((item) => item !== key) : [...current, key],
                      )
                    }
                    onReset={() => setHidden([])}
                    onClose={() => setPanel(false)}
                  />
                )}
              </>
            )}
            <ToolButton
              label={fullscreen ? "退出全屏" : "全屏"}
              icon={fullscreen ? <Minimize2 className="h-3.5 w-3.5" /> : <Maximize2 className="h-3.5 w-3.5" />}
              onClick={() => setFullscreen((current) => !current)}
            />
          </div>
        </div>
      )}

      <div className={`oss-spec-scroll min-w-0 overflow-auto ${fill ? "min-h-0 flex-1" : ""}`}>
        <table
          className="oss-spec-table w-full text-left text-sm"
          data-density={density}
          style={{ minWidth, "--oss-seq-w": seq ? "56px" : "0px" } as CSSProperties}
        >
          {pageKey && (
            <colgroup>
              {seq && <col style={{ width: 56 }} />}
              {colWidths.map((_, index) => (
                <col key={index} style={widths[index] ? { width: widths[index] } : undefined} />
              ))}
            </colgroup>
          )}
          {body}
        </table>
      </div>

      {footer && <div className="shrink-0 pt-3">{footer}</div>}
    </div>
  );
}

export function Th({
  children,
  align = "left",
  className = "",
  sortKey,
  sort = null,
  onSort,
}: {
  children?: ReactNode;
  align?: "left" | "right" | "center";
  className?: string;
  sortKey?: string;
  sort?: { key: string; dir: "asc" | "desc" } | null;
  onSort?: (key: string) => void;
}) {
  const active = sortKey && sort && sort.key === sortKey ? sort.dir : null;
  const sortable = Boolean(sortKey && onSort);
  const activate = () => {
    if (sortKey && onSort) onSort(sortKey);
  };
  return (
    <th
      scope="col"
      aria-sort={active === "asc" ? "ascending" : active === "desc" ? "descending" : sortable ? "none" : undefined}
      tabIndex={sortable ? 0 : undefined}
      onClick={sortable ? activate : undefined}
      onKeyDown={sortable ? (event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          activate();
        }
      } : undefined}
      className={`${className} ${align === "right" ? "text-right" : align === "center" ? "text-center" : "text-left"} ${
        sortable ? "cursor-pointer select-none outline-none focus-visible:bg-accent-soft focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-accent" : ""
      }`}
    >
      {sortKey ? (
        <span className={`flex items-center gap-1 ${align === "right" ? "justify-end" : ""}`}>
          <span className="min-w-0 flex-1 truncate">{children}</span>
          <span className="flex shrink-0 flex-col leading-none">
            <ChevronUp className={`h-2.5 w-2.5 ${active === "asc" ? "text-accent" : "text-muted opacity-40"}`} />
            <ChevronDown className={`h-2.5 w-2.5 ${active === "desc" ? "text-accent" : "text-muted opacity-40"}`} />
          </span>
        </span>
      ) : (
        children
      )}
    </th>
  );
}