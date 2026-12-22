import { Suspense } from "react";
import { authProvider } from "@/lib/config/auth-provider";
import { passkeySignInOffer } from "@/lib/passkey/config";
import LoginForm from "./login-form";

export default function LoginPage() {
  return (
    <Suspense fallback={<div className="min-h-screen bg-background" />}>
      <LoginForm authProvider={authProvider()} passkey={passkeySignInOffer()} />
    </Suspense>
  );
}
