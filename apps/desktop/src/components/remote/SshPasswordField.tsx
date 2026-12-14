import { useTranslation } from "react-i18next";
import { PasswordField as ArcPasswordField, type PasswordFieldProps } from "../shadcn/arc/password-field";

export function PasswordField(props: PasswordFieldProps) {
  const { t } = useTranslation();
  return <ArcPasswordField {...props} messages={{
    showPassword: t("settings.connections.editor.showPassword"),
    hidePassword: t("settings.connections.editor.hidePassword"),
  }} />;
}
