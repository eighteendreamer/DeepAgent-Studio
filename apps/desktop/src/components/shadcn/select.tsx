import * as React from "react";
import { Check, ChevronDown } from "lucide-react";

import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "./dropdown-menu";
import { MOTION } from "../ui/motion";
import { cn } from "./utils";

type SelectContextValue = {
  value: string;
  onValueChange?: (value: string) => void;
  labels: Map<string, React.ReactNode>;
  registerLabel: (value: string, label: React.ReactNode) => void;
};

const SelectContext = React.createContext<SelectContextValue | null>(null);

function useSelectContext(component: string) {
  const context = React.useContext(SelectContext);
  if (!context) {
    throw new Error(`${component} must be used inside Select`);
  }
  return context;
}

type SelectProps = {
  value: string;
  onValueChange?: (value: string) => void;
  children: React.ReactNode;
};

function Select({ value, onValueChange, children }: SelectProps) {
  const [labels, setLabels] = React.useState(() => new Map<string, React.ReactNode>());
  const registerLabel = React.useCallback((itemValue: string, label: React.ReactNode) => {
    setLabels((previous) => {
      if (previous.get(itemValue) === label) return previous;
      const next = new Map(previous);
      next.set(itemValue, label);
      return next;
    });
  }, []);

  const context = React.useMemo<SelectContextValue>(
    () => ({ value, onValueChange, labels, registerLabel }),
    [labels, onValueChange, registerLabel, value],
  );

  return (
    <SelectContext.Provider value={context}>
      <DropdownMenu>{children}</DropdownMenu>
    </SelectContext.Provider>
  );
}

const SelectTrigger = React.forwardRef<
  React.ElementRef<typeof DropdownMenuTrigger>,
  React.ComponentPropsWithoutRef<typeof DropdownMenuTrigger>
>(({ className, children, ...props }, ref) => (
  <DropdownMenuTrigger
    ref={ref}
    className={cn(
      "flex h-10 w-full min-w-0 items-center justify-between gap-2 rounded-[12px] bg-ui-tint px-3 py-2 text-[13px] text-text-base outline-none data-[placeholder]:text-text-secondary enabled:hover:bg-ui-tint-strong focus-visible:bg-ui-tint-strong data-[state=open]:bg-ui-tint-strong disabled:cursor-not-allowed disabled:opacity-50 [&>span]:line-clamp-1",
      MOTION.fast,
      className,
    )}
    {...props}
  >
    {children}
    <ChevronDown size={16} strokeWidth={1.8} className="shrink-0 text-text-secondary" aria-hidden />
  </DropdownMenuTrigger>
));
SelectTrigger.displayName = "SelectTrigger";

function SelectValue({ placeholder }: { placeholder?: React.ReactNode }) {
  const { value, labels } = useSelectContext("SelectValue");
  const label = labels.get(value) ?? placeholder ?? value;
  return <span>{label}</span>;
}

const SelectContent = React.forwardRef<
  React.ElementRef<typeof DropdownMenuContent>,
  React.ComponentPropsWithoutRef<typeof DropdownMenuContent>
>(({ className, sideOffset = 4, align = "start", ...props }, ref) => (
  <DropdownMenuContent
    ref={ref}
    sideOffset={sideOffset}
    align={align}
    collisionPadding={12}
    motionTone="compact"
    className={cn(
      "min-w-[var(--radix-dropdown-menu-trigger-width)] max-w-[var(--radix-dropdown-menu-content-available-width)] rounded-[16px]",
      className,
    )}
    {...props}
  />
));
SelectContent.displayName = "SelectContent";

type SelectItemProps = Omit<
  React.ComponentPropsWithoutRef<typeof DropdownMenuItem>,
  "onSelect"
> & {
  value: string;
  children: React.ReactNode;
};

const SelectItem = React.forwardRef<
  React.ElementRef<typeof DropdownMenuItem>,
  SelectItemProps
>(({ className, value, children, ...props }, ref) => {
  const { value: selectedValue, onValueChange, registerLabel } = useSelectContext("SelectItem");
  React.useEffect(() => {
    registerLabel(value, children);
  }, [children, registerLabel, value]);

  const selected = selectedValue === value;
  return (
    <DropdownMenuItem
      ref={ref}
      aria-current={selected ? "true" : undefined}
      onSelect={() => onValueChange?.(value)}
      className={cn(
        "w-full pr-9 text-[13px] [overflow-wrap:anywhere]",
        selected && "font-medium",
        className,
      )}
      {...props}
    >
      {selected && (
        <span className="absolute right-2.5 grid size-4 place-items-center">
          <Check size={16} strokeWidth={1.8} aria-hidden />
        </span>
      )}
      {children}
    </DropdownMenuItem>
  );
});
SelectItem.displayName = "SelectItem";

export { Select, SelectTrigger, SelectContent, SelectItem, SelectValue };
