import { memo, Suspense, useEffect, useState, type ComponentType } from "react";
import { useTranslation } from "react-i18next";
import { ViewLoadBoundary } from "./ViewLoadBoundary";

export function PagePlaceholder({ title }: { title: string }) {
  return <div role="status" aria-busy="true" data-page-pending className="mx-auto w-full max-w-4xl px-8 py-10 text-text-base">
    <h1 className="text-2xl font-semibold">{title}</h1>
    <div aria-hidden="true" className="mt-6 space-y-5">
      {["w-2/3", "w-1/2", "w-3/5", "w-1/3"].map(width =>
        <div key={width} className={`h-3 rounded bg-ui-tint-strong ${width}`} />)}
    </div>
  </div>;
}

// Share the import with hover prefetch. Commit the page as soon as its module
// resolves, without suspending the entire workspace or delaying a cached hit.
export function deferredPage<P extends object>(
  load: () => Promise<{ default: ComponentType<P> }>,
  titleKey: string,
  pendingView?: (props: P) => React.ReactNode,
) {
  let ready: ComponentType<P> | undefined;
  let pending: Promise<ComponentType<P>> | undefined;
  function preload() {
    return pending ??= load().then(module => ready = module.default, error => {
      pending = undefined;
      throw error;
    });
  }
  const Page = memo(function Page({ categoryTitle, ...props }: P & { categoryTitle?: string }) {
    const { t } = useTranslation();
    const [Loaded, setLoaded] = useState(() => ready);
    const [failure, setFailure] = useState<Error>();
    useEffect(() => {
      if (Loaded) return;
      let active = true;
      preload().then(component => {
        if (active) setLoaded(() => component);
      }, error => {
        if (active) setFailure(error instanceof Error ? error : new Error(String(error)));
      });
      return () => { active = false; };
    }, [Loaded]);
    if (failure) throw failure;
    const fallback = pendingView ? pendingView(props as P) : categoryTitle
      ? <h1 data-category-pending className="text-2xl font-semibold">{categoryTitle}</h1>
      : <PagePlaceholder title={t(titleKey)} />;
    return Loaded ? <Suspense fallback={fallback}><Loaded {...props as P} /></Suspense> : fallback;
  });
  function Boundary(props: P & { categoryTitle?: string }) {
    return <ViewLoadBoundary local><Page {...props} /></ViewLoadBoundary>;
  }
  return Object.assign(Boundary, { preload });
}
