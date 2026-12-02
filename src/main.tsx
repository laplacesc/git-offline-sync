import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { TooltipProvider } from "@/ui";
import { App } from "@/app/App";
import { connectEvents, queryClient } from "@/app/runtime";
import { startAutoCheck } from "@/features/update/updater";
import "@/styles/theme.css";

void connectEvents();
startAutoCheck();

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <TooltipProvider>
        <App />
      </TooltipProvider>
    </QueryClientProvider>
  </StrictMode>,
);
