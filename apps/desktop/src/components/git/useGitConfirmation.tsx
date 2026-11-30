import { useCallback, useEffect, useRef, useState } from "react";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle, DialogDescription } from "../shadcn/dialog";

/** WebView-safe decision dialog; closing or unmounting always cancels the operation. */
export function useGitConfirmation(scope: string) {
  const [prompt, setPrompt] = useState<string | null>(null);
  const resolve = useRef<((accepted: boolean) => void) | null>(null);
  const finish = useCallback((accepted: boolean) => {
    resolve.current?.(accepted);
    resolve.current = null;
    setPrompt(null);
  }, []);
  useEffect(() => {
    setPrompt(null);
    return () => { resolve.current?.(false); resolve.current = null; };
  }, [scope]);
  const confirm = useCallback((text: string): Promise<boolean> => {
    if (resolve.current) return Promise.resolve(false);
    setPrompt(text);
    return new Promise(accept => { resolve.current = accept; });
  }, []);
  return {
    confirm,
    dialog: <Dialog open={prompt !== null} onOpenChange={open => { if (!open) finish(false); }}>
      <DialogContent className="max-w-md"><DialogHeader className="flex-col gap-1"><DialogTitle>确认 Git 操作</DialogTitle><DialogDescription className="whitespace-pre-wrap">{prompt}</DialogDescription></DialogHeader><DialogFooter><Button variant="ghost" onClick={() => finish(false)}>取消</Button><Button onClick={() => finish(true)}>继续</Button></DialogFooter></DialogContent>
    </Dialog>,
  };
}
