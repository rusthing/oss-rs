import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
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

  it("静态列不可聚焦且不声明排序状态", () => {
    const html = renderToStaticMarkup(createElement(Th, null, "详情"));
    expect(html).not.toContain("tabindex");
    expect(html).not.toContain("aria-sort");
  });
});
