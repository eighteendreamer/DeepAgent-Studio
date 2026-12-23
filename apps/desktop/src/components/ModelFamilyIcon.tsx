import { Cpu } from "lucide-react";

const openAI = "/onboarding/gpt.png";
const icons: [RegExp, string][] = [
  [/^deepseek($|\d)/, "/providers/deepseek.svg"],
  [/^claude($|\d)/, "/agent-clis/claude-code.svg"],
  [/^gemini($|\d)/, "/providers/gemini.svg"],
  [/^(kimi|moonshot)($|\d)/, "/agent-clis/kimi-code.ico"],
  [/^(qwen|qwq|qvq|通义千问|千问)($|\d)/, "/agent-clis/qwen-code.ico"],
  [/^grok($|\d)/, "/agent-clis/grok-build.png"],
  [/^mimo($|\d)/, "/agent-clis/mimo-code.ico"],
  [/^(openai|chatgpt|gpt|codex|o[134])($|\d)/, openAI],
];

export function ModelFamilyIcon({ modelName }: { modelName: string }) {
  // A gateway namespace can differ from the family of the model it serves.
  const tokens = modelName.slice(modelName.lastIndexOf("/") + 1).toLowerCase().split(/[.\s:_-]+/);
  const src = icons.find(([pattern]) => tokens.some(token => pattern.test(token)))?.[1];
  if (!src) {
    return <Cpu aria-hidden="true" className="size-[16px] shrink-0 text-text-secondary" strokeWidth={1.8} />;
  }
  return (
    <img src={src} alt="" aria-hidden="true" draggable={false}
      className={`size-[16px] shrink-0 object-contain${src === openAI ? " dark:invert" : ""}`} />
  );
}
