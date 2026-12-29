import { Pin } from "lucide-react";
import { cn } from "../shadcn/utils";

type Props = {
  pinned: boolean;
  className?: string;
};

export function PinThumbtackIcon({ pinned, className }: Props) {
  return (
    <Pin
      aria-hidden="true"
      fill={pinned ? "currentColor" : "none"}
      className={cn("size-4 shrink-0", pinned ? "text-text-base" : "text-text-secondary", className)}
    />
  );
}
