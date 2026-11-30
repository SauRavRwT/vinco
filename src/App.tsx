import { Sidebar } from "./components/Sidebar";
import { ToastProvider } from "./components/Toast";
import { AppProvider, useApp } from "./lib/app-context";
import { Dashboard } from "./pages/Dashboard";
import { RamOptimizer } from "./pages/RamOptimizer";
import { ProcessManager } from "./pages/ProcessManager";
import { JunkCleaner } from "./pages/JunkCleaner";
import { GameProtection } from "./pages/GameProtection";
import { StartupManager } from "./pages/StartupManager";
import { Profiles } from "./pages/Profiles";
import { ActivityLogs } from "./pages/ActivityLogs";
import { SettingsPage } from "./pages/Settings";

function Shell() {
  const { page } = useApp();
  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="min-w-0 flex-1 overflow-y-auto rounded-tl-xl border-l border-t border-line bg-bg">
        <div key={page} className="page-enter mx-auto max-w-[1360px] px-8 pb-12 pt-7">
          {page === "dashboard" && <Dashboard />}
          {page === "ram" && <RamOptimizer />}
          {page === "processes" && <ProcessManager />}
          {page === "junk" && <JunkCleaner />}
          {page === "games" && <GameProtection />}
          {page === "startup" && <StartupManager />}
          {page === "profiles" && <Profiles />}
          {page === "logs" && <ActivityLogs />}
          {page === "settings" && <SettingsPage />}
        </div>
      </main>
    </div>
  );
}

export default function App() {
  return (
    <AppProvider>
      <ToastProvider>
        <Shell />
      </ToastProvider>
    </AppProvider>
  );
}
