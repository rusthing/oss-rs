import { describe, expect, it } from "vitest";
import bucketsPage from "./BucketsPage.tsx?raw";
import filesPage from "./FilesPage.tsx?raw";
import overviewPage from "./OverviewPage.tsx?raw";

const pages = [
  { file: "BucketsPage.tsx", source: bucketsPage, listName: "存储桶列表", colSpan: 6 },
  { file: "FilesPage.tsx", source: filesPage, listName: "文件列表", colSpan: 7 },
];

describe("OSS 列表加载失败状态守卫", () => {
  it.each(pages)("$file 不把查询失败显示成空列表", ({ source, listName, colSpan }) => {
    expect(source).toContain('const [loadError, setLoadError] = useState<string | null>(null);');
    expect(source).toContain("setLoadError(null);");
    expect(source).toContain("setLoadError(message);");
    expect(source).toContain(`${listName}加载失败：{loadError}`);
    expect(source).toMatch(/<Button[^>]*onClick=\{\(\) => setReloadKey\(\(key\) => key \+ 1\)\}[^>]*>\s*重试\s*<\/Button>/s);
    expect(source).toMatch(/!loading && !loadError && !rows\.length/);
    expect(source).toContain(`<td colSpan={${colSpan}}`);
    expect(source).not.toContain("colSpan={5}");
  });

  it("OverviewPage 加载失败不把统计和最近文件伪装成 0/空", () => {
    expect(overviewPage).toContain("对象存储总览加载失败：{loadError}");
    expect(overviewPage).toContain("const unavailable = !data && Boolean(loadError);");
    expect(overviewPage).toContain("unavailable ? \"—\" : \"0\"");
    expect(overviewPage).toContain("!loading && !loadError && !data?.recent.length");
    expect(overviewPage).toContain("!loadError && !data?.bucketList.length");
  });
});
