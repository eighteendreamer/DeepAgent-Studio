import { Component, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "./shadcn/button";

function ViewLoadFailure({ retry }: { retry?: () => void }) {
  const { t } = useTranslation();
  return <div role="alert" className="flex h-full min-h-40 w-full flex-col items-center justify-center gap-3 bg-bg-base text-text-base">
    <p className="text-sm">{t("viewLoading.failed")}</p>
    <Button variant="secondary" onClick={retry ?? (() => window.location.reload())}>{t("viewLoading.reload")}</Button>
  </div>;
}

export class ViewLoadBoundary extends Component<{ children: ReactNode; local?: boolean }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    return this.state.failed
      ? <ViewLoadFailure retry={this.props.local ? () => this.setState({ failed: false }) : undefined} />
      : this.props.children;
  }
}
