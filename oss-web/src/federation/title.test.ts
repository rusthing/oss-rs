import { describe, expect, it } from "vitest";
import type { AdmMenuContract } from "@/lib/adm-contract";
import { titleOfPath } from "./title";

function menu(id: string, name: string, path: string): AdmMenuContract {
  return {
    id, appId: "oss", treeCode: id, code: id, name, path, component: id,
    linkType: 1, keepAlive: false, visible: true, enabled: true,
  };
}

describe("oss 联邦标题", () => {
  it("使用后端菜单真实名称，根路径与个人中心走静态标题", () => {
    const menus = [menu("buckets", "存储桶", "/buckets"), menu("files", "文件台", "/files")];
    expect(titleOfPath("/", menus)).toBe("对象存储总览");
    expect(titleOfPath("/buckets", menus)).toBe("存储桶");
    expect(titleOfPath("/files", menus)).toBe("文件台");
    expect(titleOfPath("/profile", menus)).toBe("个人中心");
  });

  it("深链与尾斜杠匹配最长菜单，未匹配时回退应用名", () => {
    const menus = [menu("files", "文件台", "/files")];
    expect(titleOfPath("/files/", menus)).toBe("文件台");
    expect(titleOfPath("/files/detail", menus)).toBe("文件台");
    expect(titleOfPath("/unknown", menus)).toBe("对象存储");
  });
});
