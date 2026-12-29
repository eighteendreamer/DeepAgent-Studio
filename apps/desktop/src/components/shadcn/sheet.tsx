import { Dialog as SheetPrimitive } from "@base-ui/react/dialog";
import { cn } from "./utils";
import styles from "./sheet.module.css";

// The same Base UI dialog boundary as shadcn's Sheet, with an optional
// workspace portal for drawers that must stay inside a kept-alive view.
const Sheet = SheetPrimitive.Root;
const SheetTrigger = SheetPrimitive.Trigger;
const SheetClose = SheetPrimitive.Close;
const SheetTitle = SheetPrimitive.Title;
const SheetDescription = SheetPrimitive.Description;

type SheetContentProps = SheetPrimitive.Popup.Props & {
  container?: SheetPrimitive.Portal.Props["container"];
  showOverlay?: boolean;
};

function SheetContent({ container, showOverlay = true, className, children, ...props }: SheetContentProps) {
  return (
    <SheetPrimitive.Portal container={container} className={cn(styles.portal, container && styles.contained)}>
      {showOverlay && <SheetPrimitive.Backdrop className={cn(styles.backdrop, "ui-popup-shade")} />}
      <SheetPrimitive.Popup
        data-slot="sheet-content"
        data-app-surface="sheet"
        {...props}
        className={state => cn(styles.content, "ui-popup", typeof className === "function" ? className(state) : className)}
      >
        {children}
      </SheetPrimitive.Popup>
    </SheetPrimitive.Portal>
  );
}

export { Sheet, SheetTrigger, SheetClose, SheetContent, SheetTitle, SheetDescription };
