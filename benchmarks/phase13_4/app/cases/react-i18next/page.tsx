import { useTranslation } from "react-i18next";
export default function P() { const { t } = useTranslation(); return <p>{t("hello")}</p>; }
