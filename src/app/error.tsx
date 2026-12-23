"use client";

import { useEffect } from "react";

export default function ErrorPage({ error, reset }: { error: Error & { digest?: string }; reset: () => void }) {
  useEffect(() => {
    console.error("[ErrorBoundary]", error.message, error.digest);
  }, [error]);

  return (
    <div className="flex min-h-screen items-center justify-center bg-surface text-fg">
      <div className="max-w-md text-center px-6">
        <div className="mb-4 text-5xl">!</div>
        <h1 className="text-xl font-semibold mb-2">Algo deu errado</h1>
        <p className="text-fg-tertiary mb-4 text-sm">
          O LibreDB Studio encontrou um erro inesperado. Você pode tentar novamente ou reportar o problema.
        </p>
        {error.message && (
          <p className="text-xs text-danger bg-danger-tint/10 border border-danger-tint/20 rounded-md px-3 py-2 mb-4 break-words font-mono">
            {error.message}
          </p>
        )}
        {error.digest && <p className="text-fg-subtle text-xs mb-4">ID do Erro: {error.digest}</p>}
        <div className="flex gap-3 justify-center">
          <button
            onClick={reset}
            className="px-5 py-2.5 bg-brand-solid hover:bg-brand-solid-active text-white rounded-lg text-sm font-medium transition-colors"
          >
            Tentar Novamente
          </button>
          <a
            href="https://github.com/libredb/libredb-studio/issues"
            target="_blank"
            rel="noopener noreferrer"
            className="px-5 py-2.5 border border-edge hover:border-edge-hover text-fg-secondary rounded-lg text-sm font-medium transition-colors"
          >
            Reportar Problema
          </a>
        </div>
      </div>
    </div>
  );
}
