import { domAnimation, LazyMotion, MotionConfig } from "motion/react";
import * as m from "motion/react-m";
import { lazy, Suspense, type ComponentType } from "react";
import { GlassFilter } from "./components/GlassFilter";
import { Sidebar } from "./components/Sidebar";
import { SmoothScroll } from "./components/SmoothScroll";
import { ToastProvider } from "./components/Toast";
import { Spinner } from "./components/ui";
import { AppProvider, useApp, type PageId } from "./lib/app-context";

// Each page is loaded when it is first opened.
const pages: Record<PageId, ComponentType> = {
  dashboard: lazy(() => import("./pages/Dashboard").then((p) => ({ default: p.Dashboard }))),
  ram: lazy(() => import("./pages/RamOptimizer").then((p) => ({ default: p.RamOptimizer }))),
  processes: lazy(() => import("./pages/ProcessManager").then((p) => ({ default: p.ProcessManager }))),
  junk: lazy(() => import("./pages/JunkCleaner").then((p) => ({ default: p.JunkCleaner }))),
  registry: lazy(() => import("./pages/RegistryCleaner").then((p) => ({ default: p.RegistryCleaner }))),
  games: lazy(() => import("./pages/GameProtection").then((p) => ({ default: p.GameProtection }))),
  startup: lazy(() => import("./pages/StartupManager").then((p) => ({ default: p.StartupManager }))),
  profiles: lazy(() => import("./pages/Profiles").then((p) => ({ default: p.Profiles }))),
  logs: lazy(() => import("./pages/ActivityLogs").then((p) => ({ default: p.ActivityLogs }))),
  settings: lazy(() => import("./pages/Settings").then((p) => ({ default: p.SettingsPage }))),
};

function Shell() {
  const { page } = useApp();
  const Page = pages[page];
  return (
    <div className="flex h-full gap-1 p-2">
      <Sidebar />
      <SmoothScroll className="min-w-0 flex-1 overflow-y-auto [scrollbar-gutter:stable]">
        <Suspense key={page} fallback={<Spinner className="m-10" />}>
          <m.div
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.28, ease: [0.2, 0.8, 0.2, 1] }}
            className="mx-auto max-w-[1360px] px-7 pb-12 pt-6"
          >
            <Page />
          </m.div>
        </Suspense>
      </SmoothScroll>
    </div>
  );
}

function Motion() {
  const { animate } = useApp();
  return (
    <LazyMotion features={domAnimation} strict>
      <MotionConfig skipAnimations={!animate} transition={{ type: "spring", stiffness: 420, damping: 36 }}>
        <ToastProvider>
          <Shell />
        </ToastProvider>
      </MotionConfig>
    </LazyMotion>
  );
}

export default function App() {
  return (
    <AppProvider>
      <GlassFilter />
      <Motion />
    </AppProvider>
  );
}
