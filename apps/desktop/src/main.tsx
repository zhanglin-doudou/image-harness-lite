/* @refresh reload */
import { render } from "@solidjs/web";
import App from "./App";
import "./styles.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("找不到 #root 元素");
}

render(() => <App />, root);
