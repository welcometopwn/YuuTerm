import { useEffect, useState, type ComponentType } from "react";

// Mount as soon as the local module is ready. A Suspense boundary delayed the
// first terminal and dialogs even after WebView2 had finished loading them.
export function deferred<P extends object>(
  load: () => Promise<ComponentType<P>>,
) {
  let cached: ComponentType<P> | undefined;
  let pending: Promise<ComponentType<P>> | undefined;
  function preload() {
    pending ??= load().then(
      (component) => (cached = component),
      (error) => {
        pending = undefined;
        throw error;
      },
    );
    return pending;
  }
  function Deferred(props: P) {
    const [Component, setComponent] = useState(() => cached);
    const [failed, setFailed] = useState(false);
    useEffect(() => {
      if (Component || failed) return;
      let active = true;
      void preload().then(
        (module) => {
          if (active) setComponent(() => module);
        },
        () => {
          if (active) setFailed(true);
        },
      );
      return () => {
        active = false;
      };
    }, [Component, failed]);
    if (failed)
      return (
        <button onClick={() => setFailed(false)}>Retry loading view</button>
      );
    return Component ? <Component {...props} /> : null;
  }
  return Object.assign(Deferred, { preload });
}
