import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { Th } from "./data-table";

describe("DataTable 可排序表头", () => {
  it("提供键盘焦点、排序方向和 Enter/Space 处理", () => {
    const html = renderToStaticMarkup(createElement(Th, {
      sortKey: "create_ms",
      sort: { key: "create_ms", dir: "asc" },
      onSort: () => undefined,
    }, "创建时间"));
    expect(html).toContain('tabindex="0"');
    expect(html).toContain('aria-sort="ascending"');
    expect(html).toContain("cursor-pointer");
  });

  it("Enter 与 Space 均触发排序并阻止页面滚动", () => {
    const onSort = vi.fn();
    const element = Th({ sortKey: "create_ms", sort: null, onSort, children: "创建时间" });
    const preventDefault = vi.fn();
    for (const key of ["Enter", " "]) {
      element.props.onKeyDown?.({ key, preventDefault });
    }
    expect(onSort).toHaveBeenCalledTimes(2);
    expect(onSort).toHaveBeenNthCalledWith(1, "create_ms");
    expect(preventDefault).toHaveBeenCalledTimes(2);
  });

  it("静态列不可聚焦且不声明排序状态", () => {
    const html = renderToStaticMarkup(createElement(Th, null, "详情"));
    expect(html).not.toContain("tabindex");
    expect(html).not.toContain("aria-sort");
  });
});
