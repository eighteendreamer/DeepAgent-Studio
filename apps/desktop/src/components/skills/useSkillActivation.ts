import { useEffect, useState } from "react";
import { activateSkill } from "../../api";

type ActivationState = {
  id: string | null;
  attempt: number;
} & ({ status: "loading" } | { status: "ready"; body: string } | { status: "error"; error: string });

export function useSkillActivation(id: string | null) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<ActivationState>({ id: null, attempt: 0, status: "loading" });

  useEffect(() => {
    if (!id) {
      setState({ id: null, attempt, status: "loading" });
      return;
    }
    let active = true;
    setState({ id, attempt, status: "loading" });
    void activateSkill(id).then(
      result => {
        if (active) setState({ id, attempt, status: "ready", body: result?.body ?? "" });
      },
      error => {
        if (active) setState({ id, attempt, status: "error", error: error instanceof Error ? error.message : String(error) });
      },
    );
    // Tauri reads cannot be aborted; switching/closing invalidates their result.
    return () => { active = false; };
  }, [id, attempt]);

  const current: ActivationState = state.id === id && state.attempt === attempt
    ? state : { id, attempt, status: "loading" };
  return { state: current, retry: () => setAttempt(value => value + 1) };
}
