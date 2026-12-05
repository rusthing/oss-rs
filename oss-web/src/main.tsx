import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./styles.css";

// 独立站根节点也要带联邦作用域类：构建产物的 Tailwind 工具类被收进了
// @scope (.oss-federated)，不带这个类独立站会整页丢样式。
document.getElementById("root")!.classList.add("oss-federated");

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
