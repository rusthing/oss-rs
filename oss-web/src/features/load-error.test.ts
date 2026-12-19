import { describe, expect, it } from "vitest";
import bucketsPage from "./BucketsPage.tsx?raw";
import filesPage from "./FilesPage.tsx?raw";
import overviewPage from "./OverviewPage.tsx?raw";

const pages = [
  { file: "BucketsPage.tsx", source: bucketsPage, listName: "存储桶列表" },
  { file: "FilesPage.tsx", source: filesPage, listName: "文件列表" },
];

describe("OSS 列表加载失败状态守卫", () => {
  it.each(pages)("$file 不把查询失败显示成空列表", ({ source, listName }) => {
    expect(source).toContain('const [loadError, setLoadError] = useState<string | null>(null);');
    expect(source).toContain("setLoadError(null);");
    expect(source).toContain("setLoadError(message);");
    expect(source).toContain(`${listName}加载失败：{loadError}`);
    expect(source).toMatch(/<Button[^>]*onClick=\{\(\) => setReloadKey\(\(key\) => key \+ 1\)\}[^>]*>\s*重试\s*<\/Button>/s);
    // 表体交给母版 SpecTable：错误态在表格上方，空态走 locale.emptyText，页面不再手写 tbody 占位行
    expect(source).toMatch(/<SpecTable</);
    expect(source).toContain("emptyText:");
    expect(source).not.toContain("<tbody");
    expect(source).not.toContain("colSpan={");
  });

  it("OverviewPage 加载失败不把统计和最近文件伪装成 0/空", () => {
    expect(overviewPage).toContain("对象存储总览加载失败：{loadError}");
    expect(overviewPage).toContain("const unavailable = !data && Boolean(loadError);");
    expect(overviewPage).toContain("unavailable ? \"—\" : \"0\"");
    expect(overviewPage).toContain("emptyText:");
    expect(overviewPage).not.toContain("<tbody");
    expect(overviewPage).toContain("!loadError && !data?.bucketList.length");
  });
});
