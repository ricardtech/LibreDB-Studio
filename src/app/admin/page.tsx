"use client";

import { Suspense, useEffect } from "react";
import { useRouter, useSearchParams } from "next/navigation";
import { resolveAdminRedirectPath } from "@/lib/admin-sections";

function AdminRedirectInner() {
  const router = useRouter();
  const searchParams = useSearchParams();
  useEffect(() => {
    router.replace(resolveAdminRedirectPath(searchParams.get("tab") ?? undefined));
  }, [router, searchParams]);
  return null;
}

export default function AdminIndexPage() {
  return (
    <Suspense fallback={null}>
      <AdminRedirectInner />
    </Suspense>
  );
}
