import { useLayoutEffect, useRef, useState } from "react";
import { prefersReducedMotion, softEase } from "./ui/springMotion";
import { useTranslation } from "react-i18next";
import { CircleHelp, Check, ChevronLeft, ChevronRight, PenLine, X } from "lucide-react";
import type { QuestionRequest } from "../types";
import { TintButton } from "./ui/TintButton";

interface Props {
  request: QuestionRequest;
  /** How many question sets are queued, including this one. */
  queueCount?: number;
  onAnswer: (req: QuestionRequest, answers: Record<string, string>) => void;
  onDecline: (req: QuestionRequest) => void;
}

/** The free-text choice. It is not one of the model's options. */
const OTHER = "__other__";

/** The tool schema asks the model to suffix its preferred option with this. */
const RECOMMENDED_MARKER = /\s*[（(]\s*(recommended|推荐)\s*[)）]\s*$/i;

function optionLabel(label: string): { text: string; recommended: boolean } {
  return {
    text: label.replace(RECOMMENDED_MARKER, "").trim(),
    recommended: RECOMMENDED_MARKER.test(label),
  };
}

function OptionBadge({ selected, multiple, number }: { selected: boolean; multiple: boolean; number: number }) {
  const badge = useRef<HTMLSpanElement>(null);
  const previous = useRef(selected);

  useLayoutEffect(() => {
    const changed = previous.current !== selected;
    previous.current = selected;
    const node = badge.current;
    if (!multiple || !changed || !node || prefersReducedMotion()) return;

    const duration = 265;
    const settle = node.animate([{ transform: "scale(.728)" }, { transform: "scale(1)" }],
      { duration: duration * .73, easing: softEase });
    const path = node.querySelector("path");
    const length = path?.getTotalLength() ?? 0;
    const draw = path?.animate([
      { strokeDasharray: String(length), strokeDashoffset: String(length * .78) },
      { strokeDasharray: String(length), strokeDashoffset: "0" },
    ], { duration, easing: softEase });
    return () => { settle.cancel(); draw?.cancel(); };
  }, [multiple, selected]);

  return <span ref={badge} aria-hidden="true" className={`grid size-5 shrink-0 place-items-center rounded-md text-xs tabular-nums ${selected ? "bg-primary text-white" : "bg-ui-tint text-text-secondary"}`}>
    {selected ? <Check size={14} /> : number}
  </span>;
}

/**
 * One question at a time, anchored to the bottom of the window over the
 * composer: the run is blocked here, so the answer surface must not compete
 * with the transcript or hide behind it.
 */
export function AskUserQuestionCard({ request, queueCount = 1, onAnswer, onDecline }: Props) {
  const { t } = useTranslation();
  const [index, setIndex] = useState(0);
  const [picked, setPicked] = useState<Record<string, string[]>>({});
  const [otherText, setOtherText] = useState<Record<string, string>>({});

  const questions = request.questions;
  const safeIndex = Math.min(index, questions.length - 1);
  const current = questions[safeIndex];
  const choices = picked[current.question] ?? [];
  const showingOther = choices.includes(OTHER);

  const answerFor = (questionText: string): string | null => {
    const labels = picked[questionText] ?? [];
    if (labels.includes(OTHER)) {
      const text = (otherText[questionText] ?? "").trim();
      return text || null;
    }
    return labels.length > 0 ? labels.join(", ") : null;
  };

  const complete = questions.every((question) => answerFor(question.question) !== null);

  const submit = () => {
    const answers: Record<string, string> = {};
    for (const question of questions) {
      const answer = answerFor(question.question);
      if (answer) answers[question.question] = answer;
    }
    onAnswer(request, answers);
  };

  const apply = (value: string) => {
    const key = current.question;
    let next: string[];
    if (!current.multi_select) {
      next = [value];
    } else if (value === OTHER) {
      next = choices.includes(OTHER) ? [] : [OTHER];
    } else if (choices.includes(value)) {
      next = choices.filter((label) => label !== value);
    } else {
      next = [...choices.filter((label) => label !== OTHER), value];
    }
    setPicked((prev) => ({ ...prev, [key]: next }));
    // A single-choice answer moves on by itself; a multi-choice one waits until
    // the user pages forward, otherwise every tap would jump away.
    const answered = next.length > 0;
    if (value !== OTHER && answered && !current.multi_select && safeIndex < questions.length - 1) {
      setIndex(safeIndex + 1);
    }
  };

  return (
    <div data-question-card className="custom-scrollbar flex min-h-0 w-full max-w-[882px] flex-col gap-4 overflow-y-auto rounded-[20px] border border-border-theme bg-elevated-bg p-5 shadow-sm">
      <div className="flex items-start gap-2">
        <CircleHelp aria-hidden="true" size={18} className="mt-[3px] shrink-0 text-primary" />
        <p className="min-w-0 flex-1 text-base font-bold leading-6 text-text-base">
          {current.question}
          {current.multi_select && !current.question.includes("多选") && (
            <span className="ml-1.5 text-[11px] font-normal text-text-secondary">
              {t("askUserDialog.multiHint")}
            </span>
          )}
        </p>
        {queueCount > 1 && (
          <span className="mt-1 shrink-0 rounded-md bg-ui-tint px-2 py-0.5 text-[10px] text-text-secondary">
            {t("askUserDialog.pending", { count: queueCount - 1 })}
          </span>
        )}
        <div className="flex shrink-0 items-center gap-0.5 text-text-secondary">
          {questions.length > 1 && <>
            <button
              type="button"
              disabled={safeIndex === 0}
              onClick={() => setIndex(Math.max(0, safeIndex - 1))}
              className="flex h-6 w-6 items-center justify-center rounded-md transition-colors hover:bg-hover-bg disabled:opacity-35 disabled:hover:bg-transparent"
              aria-label={t("askUserDialog.previous")}
            >
              <ChevronLeft size={16} />
            </button>
            <span className="min-w-[52px] text-center text-[12px] tabular-nums">
              {t("askUserDialog.of", { current: safeIndex + 1, total: questions.length })}
            </span>
            <button
              type="button"
              disabled={safeIndex >= questions.length - 1}
              onClick={() => setIndex(Math.min(questions.length - 1, safeIndex + 1))}
              className="flex h-6 w-6 items-center justify-center rounded-md transition-colors hover:bg-hover-bg disabled:opacity-35 disabled:hover:bg-transparent"
              aria-label={t("askUserDialog.next")}
            >
              <ChevronRight size={16} />
            </button>
          </>}
          <button
            type="button"
            onClick={() => onDecline(request)}
            className="ml-1 flex h-6 w-6 items-center justify-center rounded-md transition-colors hover:bg-hover-bg"
            aria-label={t("askUserDialog.skip")}
          >
            <X size={16} />
          </button>
        </div>
      </div>

      <div className="custom-scrollbar grid min-h-[100px] grid-cols-[repeat(auto-fit,minmax(min(100%,218px),1fr))] gap-x-3 gap-y-4 overflow-y-auto overscroll-contain">
        {current.options.map((option, optionIndex) => {
          const selected = choices.includes(option.label);
          const display = optionLabel(option.label);
          return (
            <button
              key={option.label}
              type="button"
              aria-pressed={selected}
              onClick={() => apply(option.label)}
              className={`flex min-h-20 w-full min-w-0 items-center gap-2.5 rounded-xl border p-3.5 text-left transition-colors ${
                selected ? "border-primary bg-primary/5" : "border-border-theme hover:bg-hover-bg"
              }`}
            >
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-1.5">
                  <span className="break-words text-sm font-medium text-text-base">{display.text}</span>
                  {display.recommended && (
                    <span className="shrink-0 rounded-md bg-ui-tint px-1.5 py-px text-[11px] text-text-secondary">
                      {t("askUserDialog.recommended")}
                    </span>
                  )}
                </span>
                {option.description && (
                  <span className="mt-1 block break-words text-[13px] leading-snug text-text-secondary">
                    {option.description}
                  </span>
                )}
              </span>
              <OptionBadge key={`${request.question_id}:${safeIndex}`} number={optionIndex + 1}
                selected={selected} multiple={current.multi_select} />
            </button>
          );
        })}

        <label className="col-span-full flex h-[42px] min-w-0 items-center gap-2.5 rounded-xl bg-ui-tint px-3 text-text-secondary transition-colors hover:bg-ui-tint-strong focus-within:ring-1 focus-within:ring-inset focus-within:ring-primary">
          <PenLine size={16} className="shrink-0" />
          <input
            key={current.question}
            aria-label={t("askUserDialog.other")}
            value={showingOther ? otherText[current.question] ?? "" : ""}
            onChange={(event) => {
              const value = event.target.value;
              setOtherText((prev) => ({ ...prev, [current.question]: value }));
              if (!showingOther) apply(OTHER);
            }}
            onFocus={() => {
              if (!showingOther && otherText[current.question]?.trim()) apply(OTHER);
            }}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
              event.preventDefault();
              if (!showingOther || !otherText[current.question]?.trim()) return;
              if (safeIndex < questions.length - 1) setIndex(safeIndex + 1);
              else if (complete) submit();
            }}
            placeholder={t("askUserDialog.otherPlaceholder")}
            className="h-full min-w-0 flex-1 border-0 bg-transparent text-sm text-text-base outline-none placeholder:text-text-secondary"
          />
        </label>
      </div>

      <div className="flex items-center justify-end gap-2.5">
        <TintButton
          variant="default"
          className="h-9 px-4 text-sm"
          onClick={() => onDecline(request)}
        >
          {t("askUserDialog.skip")}
        </TintButton>
        <TintButton
          variant="primary"
          disabled={!complete}
          className="h-9 px-4 text-sm disabled:cursor-not-allowed disabled:opacity-40"
          onClick={submit}
        >
          {t("askUserDialog.submit")}
        </TintButton>
      </div>
    </div>
  );
}
