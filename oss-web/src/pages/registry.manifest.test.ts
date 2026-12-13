import { describe, expect, it } from "vitest";
import { PAGE_COMPONENTS, PAGE_PERMS, PAGE_PERM_EXCEPTIONS } from "./registry";
import raw from "../../../data/page-components.json?raw";

interface Manifest {
  app: string;
  components: string[];
}

describe("oss 页面注册表", () => {
  const manifest = JSON.parse(raw) as Manifest;

  it("manifest 属于 oss 且与 PAGE_COMPONENTS 完全一致", () => {
    expect(manifest.app).toBe("oss");
    expect([...manifest.components].sort()).toEqual(Object.keys(PAGE_COMPONENTS).sort());
    expect(new Set(manifest.components).size).toBe(manifest.components.length);
  });

  it("每个页面都有真实查询 URN 或结构化权限例外", () => {
    for (const component of Object.keys(PAGE_COMPONENTS)) {
      expect(
        PAGE_PERMS[component] || PAGE_PERM_EXCEPTIONS[component],
        `${component} 缺少页面权限说明`,
      ).toBeTruthy();
    }
  });
});
