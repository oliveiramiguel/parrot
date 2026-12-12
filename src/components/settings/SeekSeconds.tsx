import React from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";

const SEEK_SECONDS = [5, 10, 15, 30];

export const SeekSeconds: React.FC = React.memo(() => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const seekSeconds = getSetting("seek_seconds") ?? 5;

  const options = SEEK_SECONDS.map((seconds) => ({
    value: String(seconds),
    label: t("settings.advanced.seekSeconds.option", { seconds }),
  }));

  return (
    <SettingContainer
      title={t("settings.advanced.seekSeconds.title")}
      description={t("settings.advanced.seekSeconds.description")}
      tooltipPosition="bottom"
    >
      <Dropdown
        options={options}
        selectedValue={String(seekSeconds)}
        onSelect={(value) => updateSetting("seek_seconds", Number(value))}
        disabled={isUpdating("seek_seconds")}
      />
    </SettingContainer>
  );
});
