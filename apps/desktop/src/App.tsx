import { createSignal } from "solid-js";
import { type JSX } from "@solidjs/web";
import { Button } from "~/components/ui/button";
import { Toaster } from "~/components/ui/sonner";
import Chat from "~/pages/Chat";
import Settings from "~/pages/Settings";
import { initContextMenu } from "~/lib/context-menu";
import logo from "~/assets/logo.png";
import { initProgressListener } from "~/stores/messages";

type View = "chat" | "settings";

export default function App(): JSX.Element {
  const [view, setView] = createSignal<View>("chat");

  // App 只挂载一次，直接初始化进度事件订阅与右键菜单
  void initProgressListener();
  initContextMenu();

  return (
    <div class="flex h-screen flex-col bg-background text-foreground">
      <header class="flex items-center gap-2 border-b border-border px-4 py-2.5">
        <img src={logo} alt="Image Harness Lite logo" class="h-8 w-8 rounded" />
        <span class="mr-auto text-sm font-medium">欢迎光临～</span>
        <Button
          variant={view() === "chat" ? "default" : "ghost"}
          size="sm"
          onClick={() => setView("chat")}
        >
          对话
        </Button>
        <Button
          variant={view() === "settings" ? "default" : "ghost"}
          size="sm"
          onClick={() => setView("settings")}
        >
          设置
        </Button>
      </header>
      <main class="flex min-h-0 flex-1 flex-col">
        {view() === "chat" ? (
          <Chat onOpenSettings={() => setView("settings")} />
        ) : (
          <Settings />
        )}
      </main>
      <Toaster />
    </div>
  );
}
