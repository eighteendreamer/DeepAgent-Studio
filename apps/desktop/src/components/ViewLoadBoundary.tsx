import { Component, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";

function ViewLoadFailure() {
  const { t } = useTranslation();
  return <div role="alert" className="flex h-screen w-full flex-col items-center justify-center gap-3 bg-bg-base text-text-base">
    <p className="text-sm">{t("viewLoading.failed")}</p>
    <Button variant="secondary" onClick={() => window.location.reload()}>{t("viewLoading.reload")}</Button>
  </div>;
}

export class ViewLoadBoundary extends Component<{ children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed ? <ViewLoadFailure /> : this.props.children;
  }
}
