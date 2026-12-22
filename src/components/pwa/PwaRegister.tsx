"use client";

import { useEffect } from "react";
import { withBasePath } from "@/lib/config/base-path";

/** Registra o Service Worker para habilitar a instalação PWA no navegador. */
export function PwaRegister() {
  useEffect(() => {
    if (typeof window === "undefined" || !("serviceWorker" in navigator)) return;
    const onLoad = () => {
      navigator.serviceWorker.register(withBasePath("/sw.js")).catch(() => undefined);
    };
    if (document.readyState === "complete") {
      onLoad();
    } else {
      window.addEventListener("load", onLoad, { once: true });
    }
  }, []);

  return null;
}
